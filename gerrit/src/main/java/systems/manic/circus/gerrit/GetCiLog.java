package systems.manic.circus.gerrit;

import static java.nio.charset.StandardCharsets.UTF_8;

import com.google.gerrit.extensions.restapi.BadRequestException;
import com.google.gerrit.extensions.restapi.BinaryResult;
import com.google.gerrit.extensions.restapi.ResourceNotFoundException;
import com.google.gerrit.extensions.restapi.Response;
import com.google.gerrit.extensions.restapi.RestReadView;
import com.google.gerrit.server.change.RevisionResource;
import com.google.inject.Inject;
import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.util.UUID;
import org.kohsuke.args4j.Option;

/**
 * Streams the full log of a build of a patch set from circus, which only its own sessions can read
 * there.
 */
public class GetCiLog implements RestReadView<RevisionResource> {
  private final CiConfig.Loader ciConfigs;
  private final GetCiRuns ciRuns;
  private final GetCiGraph ciGraph;
  private final CircusApi circus;
  private String build;
  private boolean ansi;

  @Option(name = "--build", metaVar = "UUID", usage = "circus build of the patch set")
  public void setBuild(String build) {
    this.build = build;
  }

  @Option(name = "--ansi", usage = "keep the terminal escape sequences of the log")
  public void setAnsi(boolean ansi) {
    this.ansi = ansi;
  }

  @Inject
  GetCiLog(CiConfig.Loader ciConfigs, GetCiRuns ciRuns, GetCiGraph ciGraph, CircusApi circus) {
    this.ciConfigs = ciConfigs;
    this.ciRuns = ciRuns;
    this.ciGraph = ciGraph;
    this.circus = circus;
  }

  @Override
  public Response<BinaryResult> apply(RevisionResource revision) throws Exception {
    if (build == null) {
      throw new BadRequestException("build is required");
    }
    String id;
    try {
      id = UUID.fromString(build).toString();
    } catch (IllegalArgumentException e) {
      throw new BadRequestException("build is not a uuid");
    }
    CiConfig ci =
        ciConfigs
            .of(revision.getProject())
            .orElseThrow(() -> new ResourceNotFoundException("circus does not run this project"));
    // Only the builds shown on this patch set are served, so the plugin's token reads nothing else.
    GetCiGraph.CiNodeInfo shown = null;
    for (GetCiRuns.CiRunInfo run : ciRuns.runsShown(ci, revision)) {
      if (run.build != null) {
        continue;
      }
      shown =
          ciGraph.nodesOf(run.evaluation).stream()
              .filter(node -> id.equals(node.id))
              .findFirst()
              .orElse(null);
      if (shown != null) {
        break;
      }
    }
    if (shown == null) {
      throw new ResourceNotFoundException("no build " + id + " of this patch set");
    }
    String missing =
        switch (shown.status) {
          case "running" -> "This build is still running. Its log is here once it ends.";
          case "pending" -> "This build has not started yet.";
          default -> "circus has no log of " + id;
        };
    InputStream log =
        circus
            .stream("/builds/" + id + "/log")
            .orElseThrow(() -> new ResourceNotFoundException(missing));
    return Response.ok(
        new BinaryResult() {
              @Override
              public void writeTo(OutputStream os) throws IOException {
                BufferedReader reader = new BufferedReader(new InputStreamReader(log, UTF_8));
                Writer writer = new BufferedWriter(new OutputStreamWriter(os, UTF_8));
                for (String line = reader.readLine(); line != null; line = reader.readLine()) {
                  for (String text : NixLog.render(line)) {
                    writer.write(ansi ? text : NixLog.plain(text));
                    writer.write('\n');
                  }
                }
                writer.flush();
              }

              @Override
              public void close() throws IOException {
                log.close();
              }
            }
            .setContentType("text/plain")
            .setCharacterEncoding(UTF_8));
  }
}
