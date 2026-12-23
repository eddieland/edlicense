# Using edlicense with prek

[prek](https://prek.j178.dev) runs git hooks from a `prek.toml` or `.pre-commit-config.yaml` file. It installs edlicense for you and passes it the files in each commit. The same hooks work with [pre-commit](https://pre-commit.com).

## Quick Start

1. Create a license template, for example `license.txt`. edlicense has no default template, so every hook must set `--license-file`. After v0.8.0, you can leave it out and set `license-file` in `.edlicense.toml` instead:

   ```text
   Copyright (c) {{year}} Example Corp
   ```

2. Add a hook to `prek.toml` in the root of your repository:

   ```toml
   [[repos]]
   repo = "local"

   [[repos.hooks]]
   id = "edlicense-fix"
   name = "edlicense (fix license headers)"
   language = "python"
   additional_dependencies = ["edlicense==0.8.0"]
   entry = "edlicense --modify --git-only=false"
   args = ["--license-file", "license.txt"]
   types = ["text"]
   require_serial = true
   ```

3. Install the git hook, then run it once on the whole repository:

   ```bash
   prek install
   prek run edlicense-fix --all-files
   ```

If a file in a commit has no header, the hook adds one and stops the commit. Review the change, `git add` it, and commit again.

## Choosing How to Install

| Method                                            | Installs                     | First run            |
| ------------------------------------------------- | ---------------------------- | -------------------- |
| `repo = "local"` (as above)                       | Prebuilt binary from PyPI    | Seconds              |
| `repo = "https://github.com/eddieland/edlicense"` | Built from source with cargo | Minutes, then cached |

Use the `local` method unless you want `prek update` to manage the version or your platform has no prebuilt wheel.

### Hooks From This Repository

This repository provides two hooks:

- `edlicense` fails if a header is missing or its year is outdated. It changes nothing.
- `edlicense-fix` adds missing headers and updates outdated years.

```toml
[[repos]]
repo = "https://github.com/eddieland/edlicense"
rev = "v0.8.0"
hooks = [{ id = "edlicense-fix", args = ["--license-file", "license.txt"] }]
```

Releases up to v0.7.1 do not contain these hooks.

## Examples

### Check Only

To report problems without changing files, use `--dry-run` in place of `--modify`:

```toml
[[repos]]
repo = "local"

[[repos.hooks]]
id = "edlicense"
name = "edlicense (check license headers)"
language = "python"
additional_dependencies = ["edlicense==0.8.0"]
entry = "edlicense --dry-run --git-only=false"
args = ["--license-file", "license.txt", "--show-diff"]
types = ["text"]
require_serial = true
```

### Limit the Files

A `.licenseignore` file applies to hooks too, and also to edlicense runs outside prek, so it is the best place for exclusions. To limit only the hook, use prek's own filters:

```toml
[[repos]]
repo = "local"

[[repos.hooks]]
id = "edlicense-fix"
name = "edlicense (fix license headers)"
language = "python"
additional_dependencies = ["edlicense==0.8.0"]
entry = "edlicense --modify --git-only=false"
args = ["--license-file", "license.txt"]
types_or = ["rust", "python"]
exclude = "^vendor/"
require_serial = true
```

### Keep Existing Years

Add `--preserve-years` to add missing headers but leave the years in existing ones alone:

```toml
args = ["--license-file", "license.txt", "--preserve-years"]
```

### Check Only Changed Files in CI

prek selects the files, so use its options in place of edlicense's `--ratchet`:

```bash
prek run edlicense --from-ref origin/main --to-ref HEAD
```

The CI checkout needs enough history to include `origin/main`. With `actions/checkout`, set `fetch-depth: 0`.

### pre-commit's YAML Format

prek and pre-commit both read this `.pre-commit-config.yaml`:

```yaml
repos:
  - repo: local
    hooks:
      - id: edlicense-fix
        name: edlicense (fix license headers)
        language: python
        additional_dependencies: ["edlicense==0.8.0"]
        entry: edlicense --modify --git-only=false
        args: [--license-file, license.txt]
        types: [text]
        require_serial: true
```

## Why These Settings

- **`--git-only=false`**: In a git repository, edlicense by default processes only the files in git's index. It cannot read a sparse or split index, and uses the `HEAD` commit instead, so a hook with that default would skip newly added files there. prek already passes only files that git knows about, so turning it off is safe.
- **`require_serial = true`**: edlicense processes files in parallel itself. This stops prek from also starting several copies.
- **`types = ["text"]`**: This skips binary files and symlinks. edlicense then ignores the file types it has no comment style for.
