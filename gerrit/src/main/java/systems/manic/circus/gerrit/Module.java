package systems.manic.circus.gerrit;

import com.google.gerrit.extensions.registration.DynamicSet;
import com.google.gerrit.extensions.restapi.RestApiModule;
import com.google.gerrit.extensions.webui.TopMenu;
import com.google.gerrit.server.change.RevisionResource;
import com.google.gerrit.server.config.ConfigResource;
import com.google.inject.AbstractModule;

public class Module extends AbstractModule {
  @Override
  protected void configure() {
    DynamicSet.bind(binder(), TopMenu.class).to(CiTopMenu.class);
    install(
        new RestApiModule() {
          @Override
          protected void configure() {
            get(RevisionResource.REVISION_KIND, "ci-runs").to(GetCiRuns.class);
            get(RevisionResource.REVISION_KIND, "ci-graph").to(GetCiGraph.class);
            get(RevisionResource.REVISION_KIND, "ci-lanes").to(GetCiLanes.class);
            get(RevisionResource.REVISION_KIND, "log").to(GetCiLog.class);
            get(RevisionResource.REVISION_KIND, "ci-artifact").to(GetCiArtifact.class);
            post(RevisionResource.REVISION_KIND, "ci-rerun").to(PostCiRerun.class);
            get(ConfigResource.CONFIG_KIND, "ci-queue").to(GetCiQueue.class);
          }
        });
  }
}
