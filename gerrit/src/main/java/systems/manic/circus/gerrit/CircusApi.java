package systems.manic.circus.gerrit;

import com.google.common.base.Strings;
import com.google.gerrit.extensions.annotations.PluginName;
import com.google.gerrit.server.config.PluginConfig;
import com.google.gerrit.server.config.PluginConfigFactory;
import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.ArrayDeque;
import java.util.Optional;

/** Reads circus's REST API at {@code plugin.circus-checks.url}. */
@Singleton
public class CircusApi {
  /** A request that circus answered with an error status. */
  public static class CircusApiException extends IOException {
    private final int status;

    CircusApiException(String method, String path, int status) {
      super("circus answered " + status + " to " + method + " " + path);
      this.status = status;
    }

    public int getStatus() {
      return status;
    }
  }

  private static final Duration TIMEOUT = Duration.ofSeconds(10);
  private static final int MAX_LINE_CHARS = 500;

  private final HttpClient http = HttpClient.newBuilder().connectTimeout(TIMEOUT).build();
  private final Optional<String> url;
  private final Optional<String> token;

  @Inject
  CircusApi(PluginConfigFactory configs, @PluginName String pluginName) {
    PluginConfig config = configs.getFromGerritConfig(pluginName, true);
    String base = Strings.nullToEmpty(config.getString("url")).replaceAll("/+$", "");
    this.url = base.isEmpty() ? Optional.empty() : Optional.of(base);
    this.token = Optional.ofNullable(Strings.emptyToNull(config.getString("token")));
  }

  /** Returns the web URL of circus, or none if the plugin is not configured. */
  public Optional<String> url() {
    return url;
  }

  /** Returns the JSON that circus answers to a GET of a path under {@code /api/v1}. */
  public JsonElement get(String path) throws IOException, InterruptedException {
    HttpResponse<String> response =
        http.send(request(path, "application/json"), HttpResponse.BodyHandlers.ofString());
    if (response.statusCode() != 200) {
      throw new CircusApiException("GET", path, response.statusCode());
    }
    return JsonParser.parseString(response.body());
  }

  /** POSTs to a path under {@code /api/v1}, whose answer the caller does not need. */
  public void post(String path) throws IOException, InterruptedException {
    HttpRequest request =
        HttpRequest.newBuilder(request(path, "application/json"), (name, value) -> true)
            .POST(HttpRequest.BodyPublishers.noBody())
            .build();
    HttpResponse<Void> response = http.send(request, HttpResponse.BodyHandlers.discarding());
    if (response.statusCode() != 200) {
      throw new CircusApiException("POST", path, response.statusCode());
    }
  }

  /**
   * Returns the body that circus answers to a GET of a path under {@code /api/v1}, for the caller
   * to read and close, or none if circus has none.
   */
  public Optional<InputStream> stream(String path) throws IOException, InterruptedException {
    HttpResponse<InputStream> response =
        http.send(request(path, "text/plain"), HttpResponse.BodyHandlers.ofInputStream());
    if (response.statusCode() == 200) {
      return Optional.of(response.body());
    }
    response.body().close();
    if (response.statusCode() == 404) {
      return Optional.empty();
    }
    throw new CircusApiException("GET", path, response.statusCode());
  }

  /**
   * Returns the last lines of the text that circus answers to a GET of a path under {@code
   * /api/v1}, or none if circus has none.
   */
  public Optional<String> tail(String path, int lines) throws IOException, InterruptedException {
    HttpResponse<InputStream> response =
        http.send(request(path, "text/plain"), HttpResponse.BodyHandlers.ofInputStream());
    try (InputStream body = response.body()) {
      if (response.statusCode() == 404) {
        return Optional.empty();
      }
      if (response.statusCode() != 200) {
        throw new CircusApiException("GET", path, response.statusCode());
      }
      // circus sends the whole log, so only the last lines are kept while it is read.
      BufferedReader reader =
          new BufferedReader(new InputStreamReader(body, StandardCharsets.UTF_8));
      ArrayDeque<String> tail = new ArrayDeque<>(lines);
      for (String line = reader.readLine(); line != null; line = reader.readLine()) {
        for (String text : NixLog.render(line)) {
          if (tail.size() == lines) {
            tail.removeFirst();
          }
          String plain = NixLog.plain(text);
          tail.addLast(
              plain.length() > MAX_LINE_CHARS ? plain.substring(0, MAX_LINE_CHARS) : plain);
        }
      }
      return Optional.of(String.join("\n", tail));
    }
  }

  private HttpRequest request(String path, String accept) {
    HttpRequest.Builder request =
        HttpRequest.newBuilder(URI.create(url.orElseThrow() + "/api/v1" + path))
            .timeout(TIMEOUT)
            .header("Accept", accept);
    token.ifPresent(t -> request.header("Authorization", "Bearer " + t));
    return request.build();
  }
}
