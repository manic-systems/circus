package systems.manic.circus.gerrit;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import java.util.List;
import java.util.regex.Pattern;

/** Turns the lines of a log in nix's {@code --log-format internal-json} into the text they show. */
final class NixLog {
  private static final String PREFIX = "@nix ";
  private static final Pattern ANSI_ESCAPE = Pattern.compile("\u001b\\[[0-9;?]*[ -/]*[@-~]");
  // From nix's ResultType and ActivityType.
  private static final int RESULT_BUILD_LOG_LINE = 101;
  private static final int ACTIVITY_BUILD = 105;
  private static final int ACTIVITY_SUBSTITUTE = 108;

  private NixLog() {}

  /** Returns text without its terminal escape sequences. */
  static String plain(String text) {
    return ANSI_ESCAPE.matcher(text).replaceAll("");
  }

  /** Returns the lines of text that a line of the log shows, none for progress and bookkeeping. */
  static List<String> render(String line) {
    if (!line.startsWith(PREFIX)) {
      return List.of(line);
    }
    JsonObject event;
    try {
      event = JsonParser.parseString(line.substring(PREFIX.length())).getAsJsonObject();
    } catch (JsonParseException | IllegalStateException e) {
      return List.of(line);
    }
    String text =
        switch (String.valueOf(stringOf(event, "action"))) {
          case "msg" -> stringOf(event, "msg");
          case "start" -> {
            int type = intOf(event, "type");
            yield type == ACTIVITY_BUILD || type == ACTIVITY_SUBSTITUTE
                ? stringOf(event, "text")
                : null;
          }
          case "result" -> {
            JsonElement fields = event.get("fields");
            yield intOf(event, "type") == RESULT_BUILD_LOG_LINE
                    && fields instanceof JsonArray array
                    && !array.isEmpty()
                    && array.get(0).isJsonPrimitive()
                ? array.get(0).getAsString()
                : null;
          }
          default -> null;
        };
    return text == null ? List.of() : List.of(text.split("\n", -1));
  }

  private static String stringOf(JsonObject object, String member) {
    JsonElement value = object.get(member);
    return value != null && value.isJsonPrimitive() ? value.getAsString() : null;
  }

  private static int intOf(JsonObject object, String member) {
    JsonElement value = object.get(member);
    return value != null && value.isJsonPrimitive() && value.getAsJsonPrimitive().isNumber()
        ? value.getAsInt()
        : -1;
  }
}
