# AGENTS.md

Instructions for any agent working in this repository. Humans should read it too.

edlicense is a Rust command line that adds copyright license headers to source files and keeps their years current.
`README.md` describes every option.

## Why this exists

edlicense should be easy to plug into the way people already work. A GitHub Action for it does not matter to Eddie.
(His word, written down 2026-12-24.) Whom it is for, and what it gives up for speed, is under "Philosophy" in
`README.md`. No plan of what comes next is written yet.

## Commands

The toolchain is nightly (`rust-toolchain.toml`), because `.rustfmt.toml` needs it. Tests run with
[cargo-nextest](https://nexte.st/): `cargo install cargo-nextest --locked`.

```sh
cargo build
cargo nextest run --all-features           # all tests, as CI runs them
cargo nextest run <part of a test's name>  # one test; `--test git_tests` runs one file of tests/
cargo fmt --all                            # format; CI fails on a difference
make lint                                  # clippy over all features, every warning an error
make perf-test-all                         # the performance tests, which a normal run skips; slow
```

`make fmt` also applies clippy's fixes and formats `benchmarks/`, which needs `uv`. `make all` also builds the Docker
image, so it is not the check before a pull request.

## How to work

- Work on a branch and open a pull request; never push to `main`. One concern per pull request, kept small.
- Pull requests are squash-merged, and the title (or a single commit's subject) becomes the commit on `main`: give
  both the same words, ones a person can read, with a conventional commit prefix (`feat:`, `fix:`, `docs:`).
- Always run `cargo fmt --all` and `make lint` before you commit. Before you open a pull request, also run
  `cargo nextest run --all-features`. Say in it what changed, how you checked it and what you could not check.
- Open it as a draft. A fresh reviewer (an agent that did not write it) reads the diff, and its findings are settled,
  before it merges. Leave merging to Eddie unless he says otherwise.
- Record in the repository what a future session needs (a decision, a trap, a measurement): nothing else is kept.
- `CHANGELOG.md` lists every change a user can see, by release. An entry for a change that can break an existing
  command or script starts with `**Breaking:**`.
- Never create, move or delete a `v*` tag: the Tag workflow does that, for the version in `Cargo.toml`.

## Rules for the code

- A run is a dry run unless it has `--modify`. `--modify` may add a header or change a year, and must never lose any
  other part of a file: `tests/data_loss_tests.rs` holds the cases.
- **User output goes to stdout**, through `src/output.rs` or `info_log!`. Keep it clean and predictable, because
  scripts read it. Error messages and the diff of `--show-diff` go to stderr.
- **Logs go to stderr**, through `tracing`, set by `RUST_LOG` or `-v`. Never print a log to stdout.
- With `--output-format json`, stdout holds the document and nothing else. The document is a public interface
  (`docs/output-v1.schema.json`): adding a field is fine; removing or renaming one, or changing its meaning, raises
  `SCHEMA_VERSION` in `src/json_output.rs`.
- **Fail fast.** A configuration error (a missing or invalid config file, a bad argument) stops the run at once with a
  clear message. Do not continue silently with defaults.
- **Explicit over implicit.** An option or a config file that the user names must work or be an error. Never ignore it
  silently.
- Use `expect()` with a message that says why it cannot fail, or return an error. `unwrap()`, `panic!`, `todo!` and
  `dbg!` fail the lint.

## Traps

- Run the tests as a normal user. As root, two in `tests/race_condition_tests.rs` fail, because they take away file
  permissions that root does not need.
- The year of a header is updated only in the forms `Copyright (c) YEAR`, `Copyright © YEAR` and `Copyright YEAR`. A
  range such as `Copyright (c) 2019-2024` counts as a license, but its year is never updated
  (`src/processor/content_transformer.rs`).
- In a git repository, edlicense looks only at files that git knows about. To try it on scratch files, use a directory
  outside a repository, or `--git-only=false`:

  ```sh
  mkdir -p /tmp/edlicense-test && cd /tmp/edlicense-test
  echo 'Copyright {{year}} Test' > license.txt
  echo '// Copyright (c) 2020 Test' > outdated.rs
  echo '// No license' > missing.rs
  <repository>/target/debug/edlicense --license-file license.txt .
  ```

## Where to look

- `examples/`: one guide per feature (hooks, editors, git and ratchet mode, JSON output).
- `Makefile`: every target has a `##` line that says what it does, the Docker images and each performance test among
  them (`make help` lists them, but needs gawk).
