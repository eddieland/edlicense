//! Runs the hooks in `.pre-commit-hooks.yaml` the way prek and pre-commit do:
//! the `entry` command, then the user's `args`, then the staged file names.

mod common;

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use assert_cmd::Command;
use common::{git_add_and_commit, init_git_repo, run_git};
use tempfile::{TempDir, tempdir};

/// Returns the arguments in the `entry` of the hook with the given ID.
fn hook_entry_args(id: &str) -> Result<Vec<String>> {
  let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(".pre-commit-hooks.yaml");
  let manifest = fs::read_to_string(path)?;
  let entry = manifest
    .lines()
    .skip_while(|line| line.trim_end() != format!("- id: {id}"))
    .find_map(|line| line.trim().strip_prefix("entry: edlicense "))
    .with_context(|| format!("no edlicense entry for hook {id}"))?;
  Ok(entry.split_whitespace().map(String::from).collect())
}

fn hook_command(id: &str, dir: &Path, files: &[&str]) -> Result<Command> {
  let mut cmd = Command::new(env!("CARGO_BIN_EXE_edlicense"));
  cmd
    .current_dir(dir)
    .env_remove("GLOBAL_LICENSE_IGNORE")
    .args(hook_entry_args(id)?)
    .args(["--license-file", "license.txt"])
    .args(files);
  Ok(cmd)
}

/// Creates a repository with no commits and one staged file without a header.
fn repo_with_staged_file() -> Result<TempDir> {
  let dir = tempdir()?;
  init_git_repo(dir.path())?;
  fs::write(dir.path().join("license.txt"), "Copyright (c) {{year}} Acme\n")?;
  fs::write(dir.path().join("new.rs"), "fn main() {}\n")?;
  run_git(dir.path(), &["add", "new.rs"])?;
  Ok(dir)
}

#[test]
fn test_hooks_handle_first_commit() -> Result<()> {
  let dir = repo_with_staged_file()?;

  hook_command("edlicense", dir.path(), &["new.rs"])?.assert().code(1);
  hook_command("edlicense-fix", dir.path(), &["new.rs"])?
    .assert()
    .success();
  assert!(fs::read_to_string(dir.path().join("new.rs"))?.starts_with("// Copyright (c) "));
  hook_command("edlicense", dir.path(), &["new.rs"])?.assert().success();
  Ok(())
}

#[test]
fn test_hooks_do_not_skip_newly_added_files() -> Result<()> {
  let dir = repo_with_staged_file()?;
  run_git(dir.path(), &["reset"])?;
  git_add_and_commit(dir.path(), "license.txt", "Initial commit")?;
  run_git(dir.path(), &["add", "new.rs"])?;

  hook_command("edlicense", dir.path(), &["new.rs"])?.assert().code(1);
  Ok(())
}

#[test]
fn test_hooks_respect_licenseignore() -> Result<()> {
  let dir = repo_with_staged_file()?;
  fs::write(dir.path().join(".licenseignore"), "new.rs\n")?;

  hook_command("edlicense-fix", dir.path(), &["new.rs"])?
    .assert()
    .success();
  assert_eq!(fs::read_to_string(dir.path().join("new.rs"))?, "fn main() {}\n");
  Ok(())
}
