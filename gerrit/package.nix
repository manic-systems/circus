{
  gerrit,
  jdk,
  runCommand,
}:
runCommand "circus-checks.jar" {nativeBuildInputs = [jdk];} ''
  mkdir war classes
  (cd war && jar xf ${gerrit}/webapps/gerrit-*.war WEB-INF/lib)
  javac -source 21 -target 21 -nowarn -d classes \
    -cp $(echo war/WEB-INF/lib/*.jar | tr ' ' :) $(find ${./src/main/java} -name '*.java')
  printf '%s\n' \
    'Gerrit-PluginName: circus-checks' \
    'Gerrit-ApiType: plugin' \
    'Gerrit-Module: systems.manic.circus.gerrit.Module' \
    'Gerrit-HttpModule: systems.manic.circus.gerrit.HttpModule' > manifest
  jar cfm $out manifest -C classes . -C ${./src/main/resources} .
''
