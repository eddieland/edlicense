# JSON Output and Exit Codes

`--output-format json` prints one JSON document to stdout and nothing else. Use it to call `edlicense` from an editor plugin, a build rule, a coding agent or a script. Logs, errors and `--show-diff` go to stderr.

```bash
edlicense --output-format json src/
```

```json
{
  "schema_version": 1,
  "edlicense_version": "0.8.0",
  "mode": "check",
  "root": "/home/me/project",
  "files": [
    {
      "path": "src/lib.rs",
      "status": "missing"
    },
    {
      "path": "src/main.rs",
      "status": "outdated"
    }
  ],
  "summary": {
    "ok": 40,
    "missing": 1,
    "outdated": 1,
    "added": 0,
    "updated": 0,
    "ignored": 3,
    "errors": 0
  }
}
```

[`docs/output-v1.schema.json`](../docs/output-v1.schema.json) is a JSON Schema for the document. `files` lists only files that need attention, were changed, or could not be processed:

| `status`   | Mode   | Meaning                                             |
| ---------- | ------ | --------------------------------------------------- |
| `missing`  | check  | The file has no license header                      |
| `outdated` | check  | The copyright year is out of date                   |
| `added`    | modify | A header was added                                  |
| `updated`  | modify | The copyright year was changed                      |
| `error`    | both   | The file or directory could not be read or changed; `message` says why |

## Exit codes

| Code | `--output-format json`                                      | Text output (default)                       |
| ---- | ----------------------------------------------------------- | ------------------------------------------- |
| 0    | Nothing left to do. With `--modify`, also after changes     | Same, and with `--modify` even if a file could not be processed |
| 1    | Check mode: a file needs a header or a new year             | The same, or an error such as a missing license file |
| 2    | An error: a file could not be processed, or the run did not start | A command line that could not be parsed |

If the run did not start, for example because the license file is missing, or if a `--report-*` file could not be written, stdout is empty and stderr says why.

In a git repository only tracked files are checked, so a new file that you name but have not staged is not in the output. Pass `--git-only=false` to check it.

With `--stdin-filepath`, both formats use the JSON column: see [Editors and Formatters](editors.md).

## Compatibility

- A new `edlicense` release may add fields, so ignore the ones you don't know.
- Removing or renaming a field, changing its meaning, or adding a `status` raises `schema_version`.
- The text output is for people and may change in any release.

The file that `--report-json` writes is a separate format. It lists every file and has no version.

## Examples

List the files that need a header:

```bash
edlicense --output-format json | jq -r '.files[] | select(.status == "missing").path'
```
