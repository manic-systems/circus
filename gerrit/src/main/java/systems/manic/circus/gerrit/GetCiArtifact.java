package systems.manic.circus.gerrit;

import com.google.gerrit.extensions.restapi.BadRequestException;
import com.google.gerrit.extensions.restapi.BinaryResult;
import com.google.gerrit.extensions.restapi.ResourceNotFoundException;
import com.google.gerrit.extensions.restapi.Response;
import com.google.gerrit.extensions.restapi.RestReadView;
import com.google.gerrit.server.change.RevisionResource;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.inject.Inject;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.stream.Collectors;
import org.kohsuke.args4j.Option;
import systems.manic.circus.gerrit.GetCiRuns.CiRunInfo;

/**
 * Streams one file of the output of a check that passed on a patch set, such as a library that a
 * device test installs, for anyone who can see the change.
 */
public class GetCiArtifact implements RestReadView<RevisionResource> {
  private final CiConfig.Loader ciConfigs;
  private final GetCiRuns ciRuns;
  private final CircusApi circus;
  private String check;
  private String path;

  @Option(name = "--check", metaVar = "NAME", usage = "check of the patch set, as the Checks tab names it")
  public void setCheck(String check) {
    this.check = check;
  }

  @Option(name = "--path", metaVar = "FILE", usage = "file inside the check's output, such as lib/a.so")
  public void setPath(String path) {
    this.path = path;
  }

  @Inject
  GetCiArtifact(CiConfig.Loader ciConfigs, GetCiRuns ciRuns, CircusApi circus) {
    this.ciConfigs = ciConfigs;
    this.ciRuns = ciRuns;
    this.circus = circus;
  }

  @Override
  public Response<BinaryResult> apply(RevisionResource revision) throws Exception {
    if (check == null || path == null) {
      throw new BadRequestException("check and path are required");
    }
    if (Arrays.stream(path.split("/", -1)).anyMatch(part -> part.isEmpty() || part.equals(".") || part.equals(".."))) {
      throw new BadRequestException("path must name a file inside the output");
    }
    CiConfig ci =
        ciConfigs
            .of(revision.getProject())
            .orElseThrow(() -> new ResourceNotFoundException("circus does not run this project"));
    CiRunInfo run =
        ciRuns.runsShown(ci, revision).stream()
            .filter(candidate -> candidate.build != null && candidate.name.equals(check))
            .findFirst()
            .orElseThrow(() -> new ResourceNotFoundException("no check " + check + " on this patch set"));
    if (!"succeeded".equals(run.conclusion)) {
      throw new ResourceNotFoundException(check + " has not passed, so it has no output");
    }
    String product = null;
    for (JsonElement element : circus.get("/builds/" + run.build + "/products").getAsJsonArray()) {
      JsonObject candidate = element.getAsJsonObject();
      if (candidate.get("is_directory").getAsBoolean()) {
        product = candidate.get("id").getAsString();
        break;
      }
    }
    if (product == null) {
      throw new ResourceNotFoundException(check + " kept no output");
    }
    String encoded =
        Arrays.stream(path.split("/"))
            .map(part -> URLEncoder.encode(part, StandardCharsets.UTF_8).replace("+", "%20"))
            .collect(Collectors.joining("/"));
    InputStream file =
        circus
            .stream("/builds/" + run.build + "/products/" + product + "/download/" + encoded)
            .orElseThrow(() -> new ResourceNotFoundException("no " + path + " in the output of " + check));
    String name = path.substring(path.lastIndexOf('/') + 1);
    return Response.ok(
        new BinaryResult() {
              @Override
              public void writeTo(OutputStream os) throws IOException {
                file.transferTo(os);
              }

              @Override
              public void close() throws IOException {
                file.close();
              }
            }
            .setContentType("application/octet-stream")
            .setAttachmentName(name));
  }
}
