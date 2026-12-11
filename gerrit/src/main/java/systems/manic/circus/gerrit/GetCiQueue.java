package systems.manic.circus.gerrit;

import com.google.common.cache.Cache;
import com.google.common.cache.CacheBuilder;
import com.google.gerrit.entities.Project;
import com.google.gerrit.extensions.api.GerritApi;
import com.google.gerrit.extensions.client.ListChangesOption;
import com.google.gerrit.extensions.common.ChangeInfo;
import com.google.gerrit.extensions.common.RevisionInfo;
import com.google.gerrit.extensions.restapi.Response;
import com.google.gerrit.extensions.restapi.RestApiException;
import com.google.gerrit.extensions.restapi.RestReadView;
import com.google.gerrit.server.config.ConfigResource;
import com.google.gerrit.server.project.ProjectCache;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.EnumSet;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutionException;

/**
 * Lists the patch sets whose evaluations or builds are queued or running on circus, with their
 * runs, for the CI page.
 */
@Singleton
public class GetCiQueue implements RestReadView<ConfigResource> {
  /** A patch set, or a branch or tag of the release project, that circus evaluates. */
  public static class CiQueueEntry {
    public String project;
    public Integer change;
    public Integer patchSet;
    public String subject;
    public String owner;

    /** The branch or tag of a release project's evaluation, which has no change. */
    public String ref;

    public List<GetCiRuns.CiRunInfo> runs;

    /** The titles of the graph rows, in order. */
    public List<String> lanes;
  }

  private static final Duration CACHE_EXPIRY = Duration.ofSeconds(10);
  // Evaluations further back than this are not looked at for builds that still run.
  private static final int RECENT_EVALUATIONS = 20;

  private final ProjectCache projectCache;
  private final CiConfig.Loader ciConfigs;
  private final CircusApi circus;
  private final GetCiRuns ciRuns;
  private final GerritApi gerritApi;
  private final Cache<String, JsonArray> evaluationsByJobset =
      CacheBuilder.newBuilder().expireAfterWrite(CACHE_EXPIRY).maximumSize(100).build();

  @Inject
  GetCiQueue(
      ProjectCache projectCache,
      CiConfig.Loader ciConfigs,
      CircusApi circus,
      GetCiRuns ciRuns,
      GerritApi gerritApi) {
    this.projectCache = projectCache;
    this.ciConfigs = ciConfigs;
    this.circus = circus;
    this.ciRuns = ciRuns;
    this.gerritApi = gerritApi;
  }

  @Override
  public Response<List<CiQueueEntry>> apply(ConfigResource resource) throws Exception {
    Map<String, CiConfig> ciByProject = new LinkedHashMap<>();
    for (Project.NameKey project : projectCache.all()) {
      ciConfigs.of(project).ifPresent(ci -> ciByProject.putIfAbsent(ci.project(), ci));
    }

    List<CiQueueEntry> queue = new ArrayList<>();
    for (CiConfig ci : ciByProject.values()) {
      Set<String> seen = new LinkedHashSet<>();
      for (String jobset : ciRuns.jobsetsOf(ci).keySet()) {
        for (JsonElement element : evaluationsOf(jobset)) {
          JsonObject evaluation = element.getAsJsonObject();
          JsonElement change = evaluation.get("pr_number");
          String sha = evaluation.get("commit_hash").getAsString();
          if (change == null || change.isJsonNull() || !seen.add(sha)) {
            continue;
          }
          List<GetCiRuns.CiRunInfo> runs = ciRuns.runsOf(ci, sha);
          if (runs.stream().allMatch(run -> run.status.equals("completed"))) {
            continue;
          }
          CiQueueEntry entry = entryOf(change.getAsInt(), sha);
          if (entry != null) {
            entry.runs = runs;
            entry.lanes = ci.laneTitles();
            queue.add(entry);
          }
        }
      }
      if (ci.releaseProject() != null) {
        queue.addAll(releasesOf(ci));
      }
    }
    queue.sort(
        Comparator.comparing((CiQueueEntry entry) -> entry.ref == null)
            .thenComparing(entry -> entry.change, Comparator.nullsFirst(Comparator.naturalOrder()))
            .thenComparing(entry -> entry.patchSet, Comparator.nullsFirst(Comparator.naturalOrder())));
    return Response.ok(queue);
  }

  /** The release project's branch and tag evaluations whose builds or effects still run. */
  private List<CiQueueEntry> releasesOf(CiConfig ci) throws Exception {
    CiConfig release =
        new CiConfig(ci.releaseProject(), ci.label(), ci.trustedGroup(), null, ci.lanes());
    List<CiQueueEntry> entries = new ArrayList<>();
    Set<String> seen = new LinkedHashSet<>();
    for (String jobset : ciRuns.jobsetsOf(release).keySet()) {
      for (JsonElement element : evaluationsOf(jobset)) {
        JsonObject evaluation = element.getAsJsonObject();
        String sha = evaluation.get("commit_hash").getAsString();
        if (!seen.add(sha)) {
          continue;
        }
        List<GetCiRuns.CiRunInfo> runs = ciRuns.runsOf(release, sha);
        if (runs.stream().allMatch(run -> run.status.equals("completed"))) {
          continue;
        }
        JsonElement branch = evaluation.get("pr_head_branch");
        JsonElement action = evaluation.get("pr_action");
        CiQueueEntry entry = new CiQueueEntry();
        entry.project = ci.releaseProject();
        entry.ref =
            branch != null && !branch.isJsonNull()
                ? branch.getAsString()
                : action != null && !action.isJsonNull()
                    ? action.getAsString().replaceFirst("^tag:", "")
                    : sha.substring(0, 12);
        entry.subject = sha.substring(0, 12);
        entry.runs = runs;
        entry.lanes = ci.laneTitles();
        entries.add(entry);
      }
    }
    return entries;
  }

  private CiQueueEntry entryOf(int number, String sha) {
    ChangeInfo change;
    try {
      change =
          gerritApi
              .changes()
              .id(number)
              .get(EnumSet.of(ListChangesOption.DETAILED_ACCOUNTS, ListChangesOption.ALL_REVISIONS));
    } catch (RestApiException e) {
      // The change is gone or the caller cannot see it.
      return null;
    }
    RevisionInfo revision = change.revisions == null ? null : change.revisions.get(sha);
    if (revision == null) {
      return null;
    }
    CiQueueEntry entry = new CiQueueEntry();
    entry.project = change.project;
    entry.change = change._number;
    entry.patchSet = revision._number;
    entry.subject = change.subject;
    entry.owner = change.owner.name != null ? change.owner.name : change.owner.username;
    return entry;
  }

  private JsonArray evaluationsOf(String jobset) throws Exception {
    try {
      return evaluationsByJobset.get(
          jobset,
          () ->
              circus
                  .get("/evaluations?jobset_id=" + jobset + "&limit=" + RECENT_EVALUATIONS)
                  .getAsJsonObject()
                  .getAsJsonArray("items"));
    } catch (ExecutionException e) {
      throw e.getCause() instanceof Exception cause ? cause : e;
    }
  }
}
