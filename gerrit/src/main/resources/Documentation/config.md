# Configuration

The Checks tab of each change shows the circus evaluations of its patch sets,
the latest of each jobset, with their builds. The evaluations carry the label
that circus votes on. The CI page, under Browse, lists the patch sets whose
evaluations or builds are queued or running, with their runs.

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
```

- `project` is the id of the circus project that evaluates the patch sets of the
  changes. Without it, the changes of the project show no checks.
- `label` is the label that circus votes on, `Verified` by default.
