package systems.manic.circus.gerrit;

import com.google.common.cache.Cache;
import com.google.common.cache.CacheBuilder;
import com.google.gerrit.common.Nullable;
import com.google.gerrit.extensions.annotations.PluginName;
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
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ExecutionException;

/**
 * Lists every build of the evaluations shown on a patch set's Checks tab with the builds each one
 * waited on, for the dependency graph that replaces the tab's list of runs.
 */
@Singleton
public class GetCiGraph implements RestReadView<RevisionResource> {
  /** The graph's rows and the evaluations drawn in them. */
  public static class CiGraphResponse {
    public List<String> lanes;
    public List<CiGraphInfo> evaluations;
  }

  /** One evaluation's builds. */
  public static class CiGraphInfo {
    public String name;
    public String url;
    public List<CiNodeInfo> nodes;
  }

  /** One build and the ids of the builds it depends on. */
  public static class CiNodeInfo {
    public String id;
    public String job;
    public String system;
    /** The row of a check, or null for a dependency, which is drawn beside its dependents. */
    public String lane;
    public String status;
    public String startedAt;
    public String completedAt;
    public String url;
    public String logUrl;
    public List<String> dependsOn;
  }

  // The tab polls while builds run, so circus is asked at most this often per evaluation.
  private static final Duration CACHE_EXPIRY = Duration.ofSeconds(20);
  private static final int PAGE_SIZE = 200;

  private final CiConfig.Loader ciConfigs;
  private final CircusApi circus;
  private final GetCiRuns runs;
  private final String webUrl;
  private final String pluginName;
  private final Cache<String, List<CiNodeInfo>> nodesByEvaluation =
      CacheBuilder.newBuilder().expireAfterWrite(CACHE_EXPIRY).maximumSize(200).build();

  @Inject
  GetCiGraph(
      CiConfig.Loader ciConfigs,
      CircusApi circus,
      GetCiRuns runs,
      @CanonicalWebUrl @Nullable String webUrl,
      @PluginName String pluginName) {
    this.ciConfigs = ciConfigs;
    this.circus = circus;
    this.runs = runs;
    this.webUrl = webUrl;
    this.pluginName = pluginName;
  }

  @Override
  public Response<CiGraphResponse> apply(RevisionResource revision) throws Exception {
    CiGraphResponse response = new CiGraphResponse();
    response.evaluations = new ArrayList<>();
    Optional<CiConfig> ci = ciConfigs.of(revision.getProject());
    if (ci.isEmpty()) {
      response.lanes = List.of();
      return Response.ok(response);
    }
    response.lanes = ci.get().laneTitles();
    String logs =
        webUrl == null
            ? null
            : String.format(
                "%sx/%s/log/%d/%d/",
                webUrl,
                pluginName,
                revision.getChange().getChangeId(),
                revision.getPatchSet().number());
    for (GetCiRuns.CiRunInfo run : runs.runsShown(ci.get(), revision)) {
      if (run.build != null) {
        continue;
      }
      CiGraphInfo graph = new CiGraphInfo();
      graph.name = run.name;
      graph.url = run.url;
      graph.nodes = new ArrayList<>();
      for (CiNodeInfo node : nodesOf(run.evaluation)) {
        CiNodeInfo shown = copy(node);
        if (!node.job.startsWith("drv:")) {
          shown.lane = ci.get().laneOf(node.job, node.system);
        }
        if (logs != null) {
          shown.logUrl = logs + node.id;
        }
        graph.nodes.add(shown);
      }
      response.evaluations.add(graph);
    }
    return Response.ok(response);
  }

  List<CiNodeInfo> nodesOf(String evaluation) throws Exception {
    try {
      return nodesByEvaluation.get(evaluation, () -> fetch(evaluation));
    } catch (ExecutionException e) {
      throw e.getCause() instanceof Exception cause ? cause : e;
    }
  }

  private List<CiNodeInfo> fetch(String evaluation) throws Exception {
    Map<String, List<String>> dependencies = new HashMap<>();
    for (JsonElement element :
        circus.get("/evaluations/" + evaluation + "/dependencies").getAsJsonArray()) {
      JsonObject edge = element.getAsJsonObject();
      dependencies
          .computeIfAbsent(edge.get("build_id").getAsString(), id -> new ArrayList<>())
          .add(edge.get("dependency_build_id").getAsString());
    }
    List<CiNodeInfo> nodes = new ArrayList<>();
    for (JsonElement element :
        circus
            .get("/builds?evaluation_id=" + evaluation + "&kind=build&limit=" + PAGE_SIZE)
            .getAsJsonObject()
            .getAsJsonArray("items")) {
      JsonObject build = element.getAsJsonObject();
      CiNodeInfo node = new CiNodeInfo();
      node.id = build.get("id").getAsString();
      node.job = build.get("job_name").getAsString();
      node.system = stringOf(build, "system");
      node.status = build.get("status").getAsString();
      node.startedAt = stringOf(build, "started_at");
      node.completedAt = stringOf(build, "completed_at");
      node.url = circus.url().orElseThrow() + "/build/" + node.id;
      node.dependsOn = dependencies.getOrDefault(node.id, List.of());
      nodes.add(node);
    }
    return nodes;
  }

  private static CiNodeInfo copy(CiNodeInfo node) {
    CiNodeInfo copy = new CiNodeInfo();
    copy.id = node.id;
    copy.job = node.job;
    copy.system = node.system;
    copy.status = node.status;
    copy.startedAt = node.startedAt;
    copy.completedAt = node.completedAt;
    copy.url = node.url;
    copy.dependsOn = node.dependsOn;
    return copy;
  }

  private static String stringOf(JsonObject object, String member) {
    JsonElement value = object.get(member);
    return value == null || value.isJsonNull() ? null : value.getAsString();
  }
}
