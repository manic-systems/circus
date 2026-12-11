package systems.manic.circus.gerrit;

import com.google.common.cache.Cache;
import com.google.common.cache.CacheBuilder;
import com.google.gerrit.common.Nullable;
import com.google.gerrit.extensions.annotations.PluginName;
import com.google.gerrit.extensions.api.GerritApi;
import com.google.gerrit.extensions.client.ChangeKind;
import com.google.gerrit.extensions.client.ListChangesOption;
import com.google.gerrit.extensions.common.RevisionInfo;
import com.google.gerrit.extensions.restapi.Response;
import com.google.gerrit.extensions.restapi.RestReadView;
import com.google.gerrit.server.change.RevisionResource;
import com.google.gerrit.server.config.CanonicalWebUrl;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.time.Duration;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;
import java.util.concurrent.ExecutionException;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Lists the evaluations of a patch set on circus, the latest of each jobset, and their builds, for
 * the Checks tab of the change.
 */
@Singleton
public class GetCiRuns implements RestReadView<RevisionResource> {
  /** An evaluation or a build, as shown on the Checks tab. */
  public static class CiRunInfo {
    public String name;
    public String status;
    public String conclusion;
    public String url;
    public String startedAt;
    public String completedAt;

    /** The label that circus votes on, for the evaluations. */
    public String label;

    /** The system of a build, and whether it is a dependency of a job. */
    public String description;

    public List<String> tags;

    /** The graph row of a job's build, which dependencies have none of. */
    public String lane;

    /** The Gerrit URL of the full log of a build, which differs between changes. */
    public String logUrl;

    /** The end of the log of a build that failed. */
    public String log;

    /** Whether the calling user may rerun the run's evaluation. */
    public Boolean rerunnable;

    /** The circus id of a build. */
    transient String build;

    /** The circus id of the evaluation of the run. */
    transient String evaluation;

    CiRunInfo() {}

    private CiRunInfo(CiRunInfo run) {
      name = run.name;
      status = run.status;
      conclusion = run.conclusion;
      url = run.url;
      startedAt = run.startedAt;
      completedAt = run.completedAt;
      label = run.label;
      description = run.description;
      tags = run.tags;
      lane = run.lane;
      log = run.log;
      build = run.build;
      evaluation = run.evaluation;
    }
  }

  // The Checks tab and the CI page poll, so circus is asked at most this often per commit.
  private static final Duration CACHE_EXPIRY = Duration.ofSeconds(20);
  private static final Duration JOBSET_EXPIRY = Duration.ofMinutes(5);
  // The most that circus lists at once.
  private static final int PAGE_SIZE = 200;
  private static final int LOG_LINES = 100;
  private static final Duration LOG_EXPIRY = Duration.ofMinutes(30);
  // circus names a dependency build "drv:" and its derivation's store path name.
  private static final Pattern DEPENDENCY = Pattern.compile("drv:[0-9a-z]{32}-(.+)");
  // Builds that end like this never ran, so circus keeps no log of them.
  private static final Set<String> NO_LOG =
      Set.of("succeeded", "dependency_failed", "cancelled", "aborted", "unsupported_system");

  private static final Set<String> SETTLED = Set.of("succeeded", "unsupported_system");

  private static final Set<ChangeKind> UNBUILT =
      EnumSet.of(ChangeKind.TRIVIAL_REBASE, ChangeKind.NO_CODE_CHANGE, ChangeKind.NO_CHANGE);

  private final CiConfig.Loader ciConfigs;
  private final CircusApi circus;
  private final GerritApi gerritApi;
  private final CiTrust trust;
  private final String webUrl;
  private final String pluginName;
  private final Cache<String, List<CiRunInfo>> runsBySha =
      CacheBuilder.newBuilder().expireAfterWrite(CACHE_EXPIRY).maximumSize(1000).build();
  private final Cache<String, Map<String, String>> jobsetsByProject =
      CacheBuilder.newBuilder().expireAfterWrite(JOBSET_EXPIRY).maximumSize(100).build();
  private final Cache<String, Optional<String>> logsByBuild =
      CacheBuilder.newBuilder().expireAfterWrite(LOG_EXPIRY).maximumSize(500).build();

  @Inject
  GetCiRuns(
      CiConfig.Loader ciConfigs,
      CircusApi circus,
      GerritApi gerritApi,
      CiTrust trust,
      @CanonicalWebUrl @Nullable String webUrl,
      @PluginName String pluginName) {
    this.ciConfigs = ciConfigs;
    this.circus = circus;
    this.gerritApi = gerritApi;
    this.trust = trust;
    this.webUrl = webUrl;
    this.pluginName = pluginName;
  }

  @Override
  public Response<List<CiRunInfo>> apply(RevisionResource revision) throws Exception {
    Optional<CiConfig> ci = ciConfigs.of(revision.getProject());
    if (ci.isEmpty()) {
      return Response.ok(List.of());
    }
    List<CiRunInfo> runs = runsShown(ci.get(), revision);
    // Runs copied from an earlier patch set would rerun that one's evaluation, not this one's.
    boolean rerunnable =
        !runsOf(ci.get(), revision.getPatchSet().commitId().name()).isEmpty()
            && trust.allows(ci.get());
    // The log viewer's screen, which reads the change, patch set, and build from its path.
    String logs =
        webUrl == null
            ? null
            : String.format(
                "%sx/%s/log/%d/%d/",
                webUrl,
                pluginName,
                revision.getChange().getChangeId(),
                revision.getPatchSet().number());
    List<CiRunInfo> shown = new ArrayList<>();
    for (CiRunInfo run : runs) {
      CiRunInfo copy = new CiRunInfo(run);
      if (logs != null && run.build != null) {
        copy.logUrl = logs + run.build;
      }
      if (rerunnable && isRerunnable(run)) {
        copy.rerunnable = true;
      }
      shown.add(copy);
    }
    return Response.ok(shown);
  }

  /** Whether a run ended in a way that another attempt of its evaluation could change. */
  static boolean isRerunnable(CiRunInfo run) {
    return run.status.equals("completed")
        && run.conclusion != null
        && !SETTLED.contains(run.conclusion);
  }

  /** Drops the cached runs of a commit, so the next read asks circus. */
  public void forget(CiConfig ci, String sha) {
    runsBySha.invalidate(ci.project() + "@" + sha);
  }

  /**
   * Returns the runs of a patch set, or of the earlier one whose verdict it carries when it only
   * rebased that one or reworded its message, since circus copies the vote without building it.
   */
  public List<CiRunInfo> runsShown(CiConfig ci, RevisionResource revision) throws Exception {
    List<CiRunInfo> runs = runsOf(ci, revision.getPatchSet().commitId().name());
    if (!runs.isEmpty()) {
      return runs;
    }
    Map<Integer, RevisionInfo> revisions = new HashMap<>();
    Map<Integer, String> shas = new HashMap<>();
    gerritApi
        .changes()
        .id(revision.getProject().get(), revision.getChange().getChangeId())
        .get(EnumSet.of(ListChangesOption.ALL_REVISIONS))
        .revisions
        .forEach(
            (sha, info) -> {
              revisions.put(info._number, info);
              shas.put(info._number, sha);
            });
    for (int number = revision.getPatchSet().number(); number > 1; number--) {
      RevisionInfo info = revisions.get(number);
      String prior = shas.get(number - 1);
      if (info == null || !UNBUILT.contains(info.kind) || prior == null) {
        break;
      }
      List<CiRunInfo> earlier = runsOf(ci, prior);
      if (!earlier.isEmpty()) {
        return earlier;
      }
    }
    return runs;
  }

  /** Returns the latest evaluation of each jobset of a commit, each followed by its builds. */
  public List<CiRunInfo> runsOf(CiConfig ci, String sha) throws Exception {
    try {
      return runsBySha.get(ci.project() + "@" + sha, () -> fetch(ci, sha));
    } catch (ExecutionException e) {
      throw e.getCause() instanceof Exception cause ? cause : e;
    }
  }

  /** Returns the names of the jobsets of a circus project by their ids. */
  public Map<String, String> jobsetsOf(CiConfig ci) throws Exception {
    try {
      return jobsetsByProject.get(
          ci.project(),
          () -> {
            Map<String, String> jobsets = new HashMap<>();
            for (JsonElement jobset :
                circus
                    .get("/projects/" + ci.project() + "/jobsets?limit=" + PAGE_SIZE)
                    .getAsJsonObject()
                    .getAsJsonArray("items")) {
              JsonObject object = jobset.getAsJsonObject();
              jobsets.put(object.get("id").getAsString(), object.get("name").getAsString());
            }
            return jobsets;
          });
    } catch (ExecutionException e) {
      throw e.getCause() instanceof Exception cause ? cause : e;
    }
  }

  private List<CiRunInfo> fetch(CiConfig ci, String sha) throws Exception {
    Map<String, String> jobsets = jobsetsOf(ci);
    // circus lists the newest evaluation first.
    Map<String, JsonObject> latestByJobset = new LinkedHashMap<>();
    for (JsonElement element :
        circus
            .get("/evaluations?commit=" + sha + "&limit=" + PAGE_SIZE)
            .getAsJsonObject()
            .getAsJsonArray("items")) {
      JsonObject evaluation = element.getAsJsonObject();
      String jobset = evaluation.get("jobset_id").getAsString();
      // A circus without the commit filter lists every evaluation.
      if (jobsets.containsKey(jobset) && evaluation.get("commit_hash").getAsString().equals(sha)) {
        latestByJobset.putIfAbsent(jobset, evaluation);
      }
    }

    List<CiRunInfo> runs = new ArrayList<>();
    for (Map.Entry<String, JsonObject> entry : latestByJobset.entrySet()) {
      JsonObject evaluation = entry.getValue();
      String id = evaluation.get("id").getAsString();
      List<JsonObject> listed = new ArrayList<>();
      for (JsonElement element :
          circus
              .get("/builds?evaluation_id=" + id + "&kind=build&limit=" + PAGE_SIZE)
              .getAsJsonObject()
              .getAsJsonArray("items")) {
        listed.add(element.getAsJsonObject());
      }
      List<CiRunInfo> builds = new ArrayList<>();
      for (JsonObject build : listed) {
        CiRunInfo run = buildRun(build);
        run.evaluation = id;
        if (!run.tags.contains("dependency")) {
          run.lane = ci.laneOf(run.description, stringOf(build, "system"));
        }
        builds.add(run);
      }
      // Gerrit needs one name per run, and matches runs across patch sets by it.
      Map<String, Long> named = new HashMap<>();
      builds.forEach(build -> named.merge(build.name, 1L, Long::sum));
      for (int i = 0; i < builds.size(); i++) {
        if (named.get(builds.get(i).name) > 1) {
          builds.get(i).name = listed.get(i).get("job_name").getAsString();
        }
      }

      CiRunInfo run = new CiRunInfo();
      run.name = jobsets.size() == 1 ? "circus" : "circus: " + jobsets.get(entry.getKey());
      run.url = circus.url().orElseThrow() + "/evaluation/" + id;
      run.evaluation = id;
      run.startedAt = stringOf(evaluation, "started_at");
      run.label = ci.label();
      String status = evaluation.get("status").getAsString();
      switch (status) {
        case "pending" -> run.status = "queued";
        case "running" -> run.status = "in_progress";
        case "completed" -> {
          // circus votes once every build of the evaluation finished.
          if (builds.stream().anyMatch(build -> !build.status.equals("completed"))) {
            run.status = "in_progress";
          } else {
            run.status = "completed";
            run.conclusion =
                builds.stream().allMatch(build -> build.conclusion.equals("succeeded"))
                    ? "succeeded"
                    : "failed";
            run.completedAt =
                builds.stream()
                    .map(build -> build.completedAt)
                    .filter(at -> at != null)
                    .max(String::compareTo)
                    .orElse(stringOf(evaluation, "finished_at"));
          }
        }
        default -> {
          run.status = "completed";
          run.conclusion = status;
          run.completedAt = stringOf(evaluation, "finished_at");
        }
      }
      runs.add(run);
      // A dependency shows only to explain the job that it held back.
      builds.stream()
          .filter(
              build -> !(build.tags.contains("dependency") && "succeeded".equals(build.conclusion)))
          .forEach(runs::add);
    }
    return runs;
  }

  private CiRunInfo buildRun(JsonObject build) throws Exception {
    CiRunInfo run = new CiRunInfo();
    String id = build.get("id").getAsString();
    String job = build.get("job_name").getAsString();
    String system = stringOf(build, "system");
    run.tags = new ArrayList<>();
    Matcher dependency = DEPENDENCY.matcher(job);
    if (dependency.matches()) {
      run.name = dependency.group(1);
      run.tags.add("dependency");
      run.description = "Dependency " + job.substring("drv:".length());
    } else {
      run.name =
          system != null && job.startsWith(system + ".") ? job.substring(system.length() + 1) : job;
      run.description = job;
    }
    if (system != null) {
      run.tags.add(system);
    }
    run.url = circus.url().orElseThrow() + "/build/" + id;
    run.build = id;
    run.startedAt = stringOf(build, "started_at");
    String status = build.get("status").getAsString();
    switch (status) {
      case "pending" -> run.status = "queued";
      case "running" -> run.status = "in_progress";
      default -> {
        run.status = "completed";
        run.conclusion = status;
        run.completedAt = stringOf(build, "completed_at");
        if (!NO_LOG.contains(status)) {
          run.log = logOf(id, run.completedAt);
        }
      }
    }
    return run;
  }

  private String logOf(String id, String completedAt) throws Exception {
    try {
      // A restarted build keeps its id, and finishes again with a new log.
      return logsByBuild
          .get(id + "@" + completedAt, () -> circus.tail("/builds/" + id + "/log", LOG_LINES))
          .orElse(null);
    } catch (ExecutionException e) {
      throw e.getCause() instanceof Exception cause ? cause : e;
    }
  }

  private static String stringOf(JsonObject object, String member) {
    JsonElement value = object.get(member);
    return value == null || value.isJsonNull() ? null : value.getAsString();
  }
}
