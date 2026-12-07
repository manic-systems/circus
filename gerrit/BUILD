load("@com_googlesource_gerrit_bazlets//:gerrit_plugin.bzl", "gerrit_plugin")

gerrit_plugin(
    name = "circus-checks",
    srcs = glob(["src/main/java/**/*.java"]),
    manifest_entries = [
        "Gerrit-PluginName: circus-checks",
        "Gerrit-Module: systems.manic.circus.gerrit.Module",
        "Gerrit-HttpModule: systems.manic.circus.gerrit.HttpModule",
    ],
    resources = glob(["src/main/resources/**/*"]),
)
