package systems.manic.circus.gerrit;

import com.google.common.base.Strings;
import com.google.gerrit.common.Nullable;
import com.google.gerrit.entities.Project;
import com.google.gerrit.extensions.annotations.PluginName;
import com.google.gerrit.server.config.PluginConfig;
import com.google.gerrit.server.config.PluginConfigFactory;
import com.google.gerrit.server.project.NoSuchProjectException;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.regex.Pattern;

/**
 * The settings of a project whose changes circus evaluates, from the plugin's section of its
 * project.config, inherited from its parents.
 *
 * @param project the id of the circus project that evaluates the patch sets of the changes.
 * @param label the label that circus votes the result of all evaluations of a patch set on.
 * @param trustedGroup the group whose members may rerun the evaluations, or null for nobody.
 * @param releaseProject the id of the circus project that evaluates its branches and tags, whose
 *     running evaluations the CI page lists too, or null for none.
 * @param lanes the rows of the Checks tab's dependency graph, each a regular expression over job
 *     names, a space, and the row's title; jobs no row matches get a row per system.
 */
public record CiConfig(
    String project,
    String label,
    @Nullable String trustedGroup,
    @Nullable String releaseProject,
    List<String> lanes) {
  /** Returns the titles of the configured rows, in order. */
  public List<String> laneTitles() {
    List<String> titles = new ArrayList<>();
    for (String lane : lanes) {
      int space = lane.indexOf(' ');
      if (space > 0) {
        titles.add(lane.substring(space + 1));
      }
    }
    return titles;
  }

  /** Returns the title of the row that a job is drawn in. */
  public String laneOf(String job, @Nullable String system) {
    for (String lane : lanes) {
      int space = lane.indexOf(' ');
      if (space > 0 && Pattern.compile(lane.substring(0, space)).matcher(job).find()) {
        return lane.substring(space + 1);
      }
    }
    return system == null ? "builds" : system;
  }

  /** Reads the settings of projects. */
  @Singleton
  public static class Loader {
    private final PluginConfigFactory configFactory;
    private final String pluginName;
    private final CircusApi circus;

    @Inject
    Loader(PluginConfigFactory configFactory, @PluginName String pluginName, CircusApi circus) {
      this.configFactory = configFactory;
      this.pluginName = pluginName;
      this.circus = circus;
    }

    /** Returns the settings of a project, or none if circus does not evaluate it. */
    public Optional<CiConfig> of(Project.NameKey project) {
      if (circus.url().isEmpty()) {
        return Optional.empty();
      }
      PluginConfig config;
      try {
        config = configFactory.getFromProjectConfigWithInheritance(project, pluginName);
      } catch (NoSuchProjectException e) {
        return Optional.empty();
      }
      String circusProject = config.getString("project");
      if (Strings.isNullOrEmpty(circusProject)) {
        return Optional.empty();
      }
      return Optional.of(
          new CiConfig(
              circusProject,
              config.getString("label", "Verified"),
              Strings.emptyToNull(config.getString("trustedGroup")),
              Strings.emptyToNull(config.getString("releaseProject")),
              List.of(config.getStringList("lane"))));
    }
  }
}
