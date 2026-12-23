# Changelog

Every change a user of edlicense can see, by release. An entry for a change that can break an existing command or script
starts with **Breaking:**. Releases up to 0.8.0 have no section here: the
[GitHub releases](https://github.com/eddieland/edlicense/releases) list their pull requests.

## 0.9.0 (2026-12-23)

### Added

- `license-file` in `.edlicense.toml` sets the license file, relative to the config file, so a hook or a CI job needs no
  arguments. `--license-file` overrides it ([#195](https://github.com/eddieland/edlicense/pull/195)).
- With no path, `edlicense` processes the current directory
  ([#195](https://github.com/eddieland/edlicense/pull/195)).
- `--output-format json` prints one versioned JSON document to stdout, and exits 0 for nothing to do, 1 for a finding
  and 2 for an error. Text output and its exit codes did not change
  ([#198](https://github.com/eddieland/edlicense/pull/198)).
- `--stdin-filepath` checks one file from stdin, or prints it with its header with `--modify`, so an editor can add
  headers on save ([#199](https://github.com/eddieland/edlicense/pull/199)).

### Changed

- **Breaking:** a path that does not exist is an error. It used to report that all files have headers, and exit 0. A
  glob that matches nothing is still fine ([#195](https://github.com/eddieland/edlicense/pull/195)).
- **Breaking:** a file named by `--config` or `EDLICENSE_CONFIG` that does not exist is an error. It used to be ignored
  ([#195](https://github.com/eddieland/edlicense/pull/195)).
- **Breaking:** `--modify` leaves a file alone, with a warning, when the next run would not recognize the header it is
  about to add. This happens if the license does not have the word "copyright" near its start, as with a lone SPDX line,
  which used to be added again on every run. `--strict` handles such a license. The exit code is still 0
  ([#197](https://github.com/eddieland/edlicense/pull/197)).
- "No files to check." replaces "All files have license headers." when no file was selected
  ([#195](https://github.com/eddieland/edlicense/pull/195)).

### Fixed

- `--modify` no longer deletes the rest of a file under 8 KB from the first byte that is not valid UTF-8. The file is
  left as it is, with a warning ([#200](https://github.com/eddieland/edlicense/pull/200)).
- `--modify` writes a file once when it is reached under two names, through overlapping paths, a symlinked directory or a
  hard link. Two threads could write it at the same time, and leave only the header or add two. On Windows, hard links
  are not noticed ([#200](https://github.com/eddieland/edlicense/pull/200)).
- `--strict` recognizes the headers that edlicense writes for every built-in comment style and for long licenses, where
  `--strict --modify` could add another header on every run. It no longer panics on some files with multi-byte characters
  ([#197](https://github.com/eddieland/edlicense/pull/197)).
