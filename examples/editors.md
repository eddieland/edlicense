# Editors and Formatters

`--stdin-filepath PATH` reads one file from stdin and treats it as the file at `PATH`. The path selects the comment style, the `.licenseignore` rules and the config file. It does not have to exist, and it is never read or written. `--stdin-filename` is the same flag.

```bash
edlicense --modify --stdin-filepath src/new.rs < buffer
```

- **With `--modify`**, the whole file is printed to stdout, with its header added or its year updated. If there is nothing to do, or the file is ignored, it is printed as it came in. The exit code is 0.
- **Without `--modify`**, the exit code is 1 if the file needs a header or a new year, and 0 if not. `--output-format json` prints the [JSON document](json_output.md).
- **On an error**, the exit code is 2 and stdout is empty, so an editor keeps its buffer. The message is on stderr.

Set `license-file` in `.edlicense.toml` so that the editor needs no other flags. `edlicense` looks for the git repository of the file first, then upwards for the config file, so the editor can start it from any directory. New files that git doesn't track yet are checked too.

## Neovim

With [conform.nvim](https://github.com/stevearc/conform.nvim):

```lua
require("conform").setup({
  formatters = {
    edlicense = {
      command = "edlicense",
      args = { "--modify", "--stdin-filepath", "$FILENAME" },
      stdin = true,
    },
  },
  formatters_by_ft = {
    rust = { "rustfmt", "edlicense" },
    python = { "ruff_format", "edlicense" },
  },
  format_on_save = {},
})
```

## Zed

In `settings.json`. Formatters run in order:

```json
{
  "languages": {
    "Python": {
      "format_on_save": "on",
      "formatter": [
        { "external": { "command": "ruff", "arguments": ["format", "--stdin-filename", "{buffer_path}", "-"] } },
        { "external": { "command": "edlicense", "arguments": ["--modify", "--stdin-filepath", "{buffer_path}"] } }
      ]
    }
  }
}
```

## Helix

Helix runs one formatter per language, so call both from a shell. In `languages.toml`:

```toml
[[language]]
name = "python"
auto-format = true
formatter = { command = "bash", args = ["-o", "pipefail", "-c", "ruff format --stdin-filename \"$1\" - | edlicense --modify --stdin-filepath \"$1\"", "bash", "%{buffer_name}"] }
```

`pipefail` matters. Without it, a syntax error in `ruff` would replace the buffer with an empty file and a header.

## dprint

With the [exec plugin](https://github.com/dprint/dprint-plugin-exec), in `dprint.json`:

```json
{
  "exec": {
    "cwd": "${configDir}",
    "commands": [
      {
        "command": "edlicense --modify --stdin-filepath {{file_path}}",
        "exts": ["rs", "py", "ts"],
        "cacheKeyFiles": [".edlicense.toml", "LICENSE_HEADER.txt"]
      }
    ]
  }
}
```

## Other tools

Any tool that sends a file to stdin and reads the result from stdout works in the same way. Only the Neovim setup above was tested in the editor. The others follow the documentation of each tool.
