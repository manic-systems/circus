package systems.manic.circus.gerrit;

import com.google.gerrit.extensions.restapi.Response;
import com.google.gerrit.extensions.restapi.RestReadView;
import com.google.gerrit.server.change.RevisionResource;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Optional;
import java.util.Set;

/** Sums up the checks of a patch set per row of its dependency graph, for the change list. */
@Singleton
public class GetCiLanes implements RestReadView<RevisionResource> {
  /** Whether circus has evaluated the patch set, and its rows if it built any checks. */
  public static class CiLanesResponse {
    /** One of unevaluated, evaluating, or built. */
    public String state;

    public List<CiLaneInfo> lanes;
  }

  /** The checks of one row and the state that the row shows. */
  public static class CiLaneInfo {
    public String lane;
    /** One of failed, running, pending, or succeeded, the first that any check of it is in. */
    public String status;
    public int passed;
    public int total;
  }

  private static final Set<String> PASSED = Set.of("succeeded", "unsupported_system");
  private static final List<String> SEVERITY = List.of("failed", "running", "pending", "succeeded");

  private final CiConfig.Loader ciConfigs;
  private final GetCiRuns runs;
  private final GetCiGraph graph;

  @Inject
  GetCiLanes(CiConfig.Loader ciConfigs, GetCiRuns runs, GetCiGraph graph) {
    this.ciConfigs = ciConfigs;
    this.runs = runs;
    this.graph = graph;
  }

  @Override
  public Response<CiLanesResponse> apply(RevisionResource revision) throws Exception {
    Optional<CiConfig> ci = ciConfigs.of(revision.getProject());
    if (ci.isEmpty()) {
      return Response.none();
    }
    List<GetCiRuns.CiRunInfo> evaluations =
        runs.runsShown(ci.get(), revision).stream().filter(run -> run.build == null).toList();
    Map<String, CiLaneInfo> lanes = new LinkedHashMap<>();
    for (String title : ci.get().laneTitles()) {
      lanes.put(title, null);
    }
    for (GetCiRuns.CiRunInfo run : evaluations) {
      for (GetCiGraph.CiNodeInfo node : graph.nodesOf(run.evaluation)) {
        if (node.job.startsWith("drv:")) {
          continue;
        }
        String title = ci.get().laneOf(node.job, node.system);
        CiLaneInfo lane = lanes.get(title);
        if (lane == null) {
          lane = new CiLaneInfo();
          lane.lane = title;
          lane.status = "succeeded";
          lanes.put(title, lane);
        }
        lane.total++;
        String status =
            PASSED.contains(node.status)
                ? "succeeded"
                : SEVERITY.contains(node.status) ? node.status : "failed";
        if (status.equals("succeeded")) {
          lane.passed++;
        }
        if (SEVERITY.indexOf(status) < SEVERITY.indexOf(lane.status)) {
          lane.status = status;
        }
      }
    }
    CiLanesResponse response = new CiLanesResponse();
    response.lanes = lanes.values().stream().filter(Objects::nonNull).toList();
    if (evaluations.isEmpty()) {
      response.state = "unevaluated";
    } else if (response.lanes.isEmpty()) {
      response.state = "evaluating";
    } else {
      response.state = "built";
    }
    return Response.ok(response);
  }
}
