package systems.manic.circus.gerrit;

import com.google.common.base.Strings;
import com.google.gerrit.extensions.annotations.PluginName;
import com.google.gerrit.server.config.PluginConfig;
import com.google.gerrit.server.config.PluginConfigFactory;
import com.google.gson.JsonElement;
import com.google.gson.JsonParser;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.io.IOException;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.Optional;

/** Reads circus's REST API at {@code plugin.circus-checks.url}. */
@Singleton
public class CircusApi {
  /** A request that circus answered with an error status. */
  public static class CircusApiException extends IOException {
    private final int status;

    CircusApiException(String path, int status) {
      super("circus answered " + status + " to GET " + path);
      this.status = status;
    }

    public int getStatus() {
      return status;
    }
  }

  private static final Duration TIMEOUT = Duration.ofSeconds(10);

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
    HttpRequest.Builder request =
        HttpRequest.newBuilder(URI.create(url.orElseThrow() + "/api/v1" + path))
            .timeout(TIMEOUT)
            .header("Accept", "application/json");
    token.ifPresent(t -> request.header("Authorization", "Bearer " + t));
    HttpResponse<String> response =
        http.send(request.build(), HttpResponse.BodyHandlers.ofString());
    if (response.statusCode() != 200) {
      throw new CircusApiException(path, response.statusCode());
    }
    return JsonParser.parseString(response.body());
  }
}
