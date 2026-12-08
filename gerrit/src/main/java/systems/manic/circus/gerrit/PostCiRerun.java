package systems.manic.circus.gerrit;

import com.google.gerrit.extensions.restapi.AuthException;
import com.google.gerrit.extensions.restapi.BadRequestException;
import com.google.gerrit.extensions.restapi.ResourceConflictException;
import com.google.gerrit.extensions.restapi.ResourceNotFoundException;
import com.google.gerrit.extensions.restapi.Response;
import com.google.gerrit.extensions.restapi.RestModifyView;
import com.google.gerrit.server.change.RevisionResource;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.util.Optional;
import systems.manic.circus.gerrit.GetCiRuns.CiRunInfo;

/** Reruns the failed builds of the evaluation that a check of a patch set belongs to. */
@Singleton
public class PostCiRerun implements RestModifyView<RevisionResource, PostCiRerun.Input> {
  public static class Input {
    /** The name of the check, as the Checks tab shows it. */
    public String check;
  }

  private final CiConfig.Loader ciConfigs;
  private final CiTrust trust;
  private final GetCiRuns runs;
  private final CircusApi circus;

  @Inject
  PostCiRerun(CiConfig.Loader ciConfigs, CiTrust trust, GetCiRuns runs, CircusApi circus) {
    this.ciConfigs = ciConfigs;
    this.trust = trust;
    this.runs = runs;
    this.circus = circus;
  }

  @Override
  public Response<String> apply(RevisionResource revision, Input input) throws Exception {
    Optional<CiConfig> ci = ciConfigs.of(revision.getProject());
    if (ci.isEmpty()) {
      throw new ResourceNotFoundException("circus does not evaluate " + revision.getProject());
    }
    if (!trust.allows(ci.get())) {
      throw new AuthException("Only members of the CI trusted group can rerun checks");
    }
    if (input == null || input.check == null) {
      throw new BadRequestException("check is required");
    }
    String sha = revision.getPatchSet().commitId().name();
    CiRunInfo run =
        runs.runsOf(ci.get(), sha).stream()
            .filter(candidate -> candidate.name.equals(input.check))
            .findFirst()
            .orElseThrow(
                () -> new ResourceNotFoundException("No check " + input.check + " on this patch set"));
    if (!GetCiRuns.isRerunnable(run)) {
      throw new ResourceConflictException(input.check + " has nothing to rerun");
    }
    try {
      circus.post("/evaluations/" + run.evaluation + "/restart");
    } catch (CircusApi.CircusApiException e) {
      if (e.getStatus() == 409) {
        throw new ResourceConflictException("circus cannot restart this evaluation yet", e);
      }
      throw e;
    }
    runs.forget(ci.get(), sha);
    return Response.ok("Rerunning");
  }
}
