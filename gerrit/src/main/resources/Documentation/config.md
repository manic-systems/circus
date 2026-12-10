# Configuration

The Checks tab of each change shows the circus evaluations of its patch sets,
the latest of each jobset, with their builds drawn as a dependency graph. The
evaluations carry the label that circus votes on. Change lists get a CI column
with one icon per row of that graph. The CI page, under Browse, lists the patch
sets whose evaluations or builds are queued or running, with their runs.

circus is set in the `plugin "circus-checks"` section of `gerrit.config`, and
its token in that of `secure.config`.

```
[plugin "circus-checks"]
  url = https://ci.example.org
```

- `url` is the web URL of circus. Without it, the plugin shows nothing.
- `token` is an API key of circus, sent as a bearer token, for a circus that
  requires one to read its API. Any key can read. Set it in `secure.config`.

The project is set in the `plugin "circus-checks"` section of the
`project.config` of the project, or of a parent project.

```
[plugin "circus-checks"]
  project = 45e240f4-0b45-4844-8c8a-a9b5168a1c75
  label = Verified
  lane = ^aarch64-darwin\\. macOS
  lane = . Linux
```

- `project` is the id of the circus project that evaluates the patch sets of the
  changes. Without it, the changes of the project show no checks.
- `label` is the label that circus votes on, `Verified` by default.
- `lane` is a row of the graph, a regular expression over job names, a space,
  and the row's title. A check goes to the first row whose expression matches
  its job, else to a row named after its system, and a dependency to the row of
  its dependents. Rows are drawn in the order they are listed.
