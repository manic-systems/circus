package systems.manic.circus.gerrit;

import com.google.common.cache.Cache;
import com.google.common.cache.CacheBuilder;
import com.google.gerrit.extensions.restapi.Response;
import com.google.gerrit.extensions.restapi.RestReadView;
import com.google.gerrit.server.change.RevisionResource;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ExecutionException;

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
  }

  // The Checks tab and the CI page poll, so circus is asked at most this often per commit.
  private static final Duration CACHE_EXPIRY = Duration.ofSeconds(20);
  private static final Duration JOBSET_EXPIRY = Duration.ofMinutes(5);
  // The most that circus lists at once.
  private static final int PAGE_SIZE = 200;

  private final CiConfig.Loader ciConfigs;
  private final CircusApi circus;
  private final Cache<String, List<CiRunInfo>> runsBySha =
      CacheBuilder.newBuilder().expireAfterWrite(CACHE_EXPIRY).maximumSize(1000).build();
  private final Cache<String, Map<String, String>> jobsetsByProject =
      CacheBuilder.newBuilder().expireAfterWrite(JOBSET_EXPIRY).maximumSize(100).build();

  @Inject
  GetCiRuns(CiConfig.Loader ciConfigs, CircusApi circus) {
    this.ciConfigs = ciConfigs;
    this.circus = circus;
  }

  @Override
  public Response<List<CiRunInfo>> apply(RevisionResource revision) throws Exception {
    Optional<CiConfig> ci = ciConfigs.of(revision.getProject());
    if (ci.isEmpty()) {
      return Response.ok(List.of());
    }
    return Response.ok(runsOf(ci.get(), revision.getPatchSet().commitId().name()));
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
      List<CiRunInfo> builds = new ArrayList<>();
      for (JsonElement element :
          circus
              .get("/builds?evaluation_id=" + id + "&kind=build&limit=" + PAGE_SIZE)
              .getAsJsonObject()
              .getAsJsonArray("items")) {
        builds.add(buildRun(element.getAsJsonObject()));
      }

      CiRunInfo run = new CiRunInfo();
      run.name = jobsets.get(entry.getKey());
      run.url = circus.url().orElseThrow() + "/evaluation/" + id;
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
      runs.addAll(builds);
    }
    return runs;
  }

  private CiRunInfo buildRun(JsonObject build) {
    CiRunInfo run = new CiRunInfo();
    run.name = build.get("job_name").getAsString();
    run.url = circus.url().orElseThrow() + "/build/" + build.get("id").getAsString();
    run.startedAt = stringOf(build, "started_at");
    String status = build.get("status").getAsString();
    switch (status) {
      case "pending" -> run.status = "queued";
      case "running" -> run.status = "in_progress";
      default -> {
        run.status = "completed";
        run.conclusion = status;
        run.completedAt = stringOf(build, "completed_at");
      }
    }
    return run;
  }

  private static String stringOf(JsonObject object, String member) {
    JsonElement value = object.get(member);
    return value == null || value.isJsonNull() ? null : value.getAsString();
  }
}
