package systems.manic.circus.gerrit;

import com.google.gerrit.entities.GroupReference;
import com.google.gerrit.server.CurrentUser;
import com.google.gerrit.server.account.GroupBackend;
import com.google.gerrit.server.account.GroupBackends;
import com.google.inject.Inject;
import com.google.inject.Provider;
import com.google.inject.Singleton;

/** Whether the calling user may rerun the evaluations of a project, as its trusted group says. */
@Singleton
public class CiTrust {
  private final Provider<CurrentUser> user;
  private final GroupBackend groups;

  @Inject
  CiTrust(Provider<CurrentUser> user, GroupBackend groups) {
    this.user = user;
    this.groups = groups;
  }

  public boolean allows(CiConfig ci) {
    if (ci.trustedGroup() == null || !user.get().isIdentifiedUser()) {
      return false;
    }
    GroupReference group = GroupBackends.findExactSuggestion(groups, ci.trustedGroup());
    return group != null && user.get().getEffectiveGroups().contains(group.getUUID());
  }
}
