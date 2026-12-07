package systems.manic.circus.gerrit;

import com.google.gerrit.extensions.annotations.PluginName;
import com.google.gerrit.extensions.client.MenuItem;
import com.google.gerrit.extensions.webui.TopMenu;
import com.google.inject.Inject;
import com.google.inject.Singleton;
import java.util.List;

/** Links the CI page from the Browse menu. */
@Singleton
public class CiTopMenu implements TopMenu {
  private final List<MenuEntry> entries;

  @Inject
  CiTopMenu(@PluginName String pluginName) {
    entries =
        List.of(
            new MenuEntry("Browse", List.of(new MenuItem("CI", "/x/" + pluginName + "/ci", ""))));
  }

  @Override
  public List<MenuEntry> getEntries() {
    return entries;
  }
}
