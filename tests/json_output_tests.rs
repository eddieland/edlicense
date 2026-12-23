//! Tests for `--output-format json` and the exit codes that go with it.

use std::fs;

use assert_cmd::Command;
use serde_json::{Value, json};
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A directory with one missing, one outdated, one current and one ignored file.
fn workspace() -> Result<TempDir, Box<dyn std::error::Error>> {
  let dir = TempDir::new()?;
  fs::write(dir.path().join("license.txt"), "Copyright (c) {{year}} Test\n")?;
  fs::create_dir(dir.path().join("src"))?;
  fs::write(dir.path().join("src/missing.rs"), "fn a() {}\n")?;
  fs::write(
    dir.path().join("src/outdated.rs"),
    "// Copyright (c) 2020 Test\n\nfn b() {}\n",
  )?;
  fs::write(
    dir.path().join("src/current.rs"),
    "// Copyright (c) 2026 Test\n\nfn c() {}\n",
  )?;
  fs::write(dir.path().join("src/ignored.rs"), "fn d() {}\n")?;
  fs::write(dir.path().join("src/.licenseignore"), "ignored.rs\n")?;
  Ok(dir)
}

fn edlicense(dir: &TempDir, args: &[&str]) -> Command {
  let mut command = Command::new(assert_cmd::cargo::cargo_bin!("edlicense"));
  command
    .current_dir(dir.path())
    .env_remove("EDLICENSE_CONFIG")
    .env_remove("GLOBAL_LICENSE_IGNORE")
    .args(["--output-format", "json", "--year", "2026", "--git-only=false"])
    .args(args);
  command
}

fn document(output: &[u8]) -> Value {
  serde_json::from_slice(output).expect("stdout must be exactly one JSON document")
}

#[test]
fn check_lists_what_needs_attention() -> TestResult {
  let dir = workspace()?;
  // -v and --show-diff also print, but must keep off stdout
  let assert = edlicense(&dir, &["-f", "license.txt", "-v", "--show-diff", "src"])
    .assert()
    .code(1);
  let output = document(&assert.get_output().stdout);

  assert_eq!(output["schema_version"], 1);
  assert_eq!(output["mode"], "check");
  let files: Vec<_> = output["files"].as_array().expect("array").iter().collect();
  assert_eq!(files.len(), 2);
  assert!(files[0]["path"].as_str().expect("path").ends_with("missing.rs"));
  assert_eq!(files[0]["status"], "missing");
  assert_eq!(files[1]["status"], "outdated");
  // Ignored: ignored.rs, and .licenseignore, which has no comment style
  assert_eq!(
    output["summary"],
    json!({"ok": 1, "missing": 1, "outdated": 1, "added": 0, "updated": 0, "ignored": 2, "errors": 0})
  );
  Ok(())
}

#[test]
fn modify_reports_changes_and_then_nothing() -> TestResult {
  let dir = workspace()?;
  let assert = edlicense(&dir, &["-f", "license.txt", "--modify", "-v", "src"])
    .assert()
    .code(0);
  let output = document(&assert.get_output().stdout);
  assert_eq!(output["mode"], "modify");
  assert_eq!(output["files"][0]["status"], "added");
  assert_eq!(output["files"][1]["status"], "updated");

  let assert = edlicense(&dir, &["-f", "license.txt", "src"]).assert().code(0);
  let output = document(&assert.get_output().stdout);
  assert_eq!(output["files"], json!([]));
  assert_eq!(output["summary"]["ok"], 3);
  Ok(())
}

#[test]
fn paths_are_relative_to_the_git_root_from_a_subdirectory() -> TestResult {
  let dir = workspace()?;
  git2::Repository::init(dir.path())?;
  let assert = edlicense(&dir, &["-f", "../license.txt", "missing.rs"])
    .current_dir(dir.path().join("src"))
    .assert()
    .code(1);
  let output = document(&assert.get_output().stdout);
  assert_eq!(
    output["files"],
    json!([{"path": "src/missing.rs", "status": "missing"}])
  );
  assert!(!output["root"].as_str().expect("root").ends_with('/'));
  Ok(())
}

#[test]
fn a_file_that_cannot_be_processed_is_an_error_in_both_modes() -> TestResult {
  let dir = workspace()?;
  fs::write(dir.path().join("src/binary.rs"), [0xff, 0xfe, 0x00])?;
  for mode in ["--dry-run", "--modify"] {
    let assert = edlicense(&dir, &["-f", "license.txt", mode, "src"]).assert().code(2);
    let output = document(&assert.get_output().stdout);
    assert_eq!(output["summary"]["errors"], 1);
    let file = &output["files"][0];
    assert!(file["path"].as_str().expect("path").ends_with("binary.rs"));
    assert_eq!(file["status"], "error");
    assert!(file["message"].as_str().expect("message").contains("utf-8"));
  }
  Ok(())
}

/// A gate must not pass when part of the tree was not checked.
#[cfg(unix)]
#[test]
fn a_directory_that_cannot_be_read_is_an_error() -> TestResult {
  use std::os::unix::fs::PermissionsExt;

  let dir = workspace()?;
  let secret = dir.path().join("src/secret");
  fs::create_dir(&secret)?;
  fs::set_permissions(&secret, fs::Permissions::from_mode(0o000))?;
  if fs::read_dir(&secret).is_ok() {
    return Ok(()); // root can read everything
  }
  let assert = edlicense(&dir, &["-f", "license.txt", "src"]).assert().code(2);
  fs::set_permissions(&secret, fs::Permissions::from_mode(0o755))?;
  let output = document(&assert.get_output().stdout);
  assert_eq!(output["summary"]["errors"], 1);
  Ok(())
}

#[test]
fn a_run_that_cannot_start_exits_2_with_empty_stdout() -> TestResult {
  let dir = workspace()?;
  for args in [
    &["src"][..],
    &["-f", "nope.txt", "src"][..],
    &["-f", "license.txt", "nope.rs"][..],
    &["-f", "license.txt", "--config", "nope.toml", "src"][..],
    &["-f", "license.txt", "--git-only=true", "src"][..],
    &["-f", "license.txt", "--report-csv", "nope/report.csv", "src/current.rs"][..],
  ] {
    let assert = edlicense(&dir, args).assert().code(2);
    assert!(assert.get_output().stdout.is_empty(), "{args:?}");
    assert!(!assert.get_output().stderr.is_empty(), "{args:?}");
  }
  Ok(())
}

#[test]
fn no_files_is_an_empty_document() -> TestResult {
  let dir = workspace()?;
  let assert = edlicense(&dir, &["-f", "license.txt", "none/*.rs"]).assert().code(0);
  let output = document(&assert.get_output().stdout);
  assert_eq!(output["files"], json!([]));
  Ok(())
}

/// Scripts rely on the exit codes of the default output, so they must not move.
#[test]
fn text_output_keeps_its_exit_codes() -> TestResult {
  let dir = workspace()?;
  fs::write(dir.path().join("src/binary.rs"), [0xff, 0xfe, 0x00])?;
  let run = |args: &[&str]| {
    let mut command = Command::new(assert_cmd::cargo::cargo_bin!("edlicense"));
    command.current_dir(dir.path()).env_remove("EDLICENSE_CONFIG");
    command.args(["--git-only=false"]).args(args).assert()
  };
  run(&["-f", "license.txt", "src"]).code(1);
  run(&["-f", "nope.txt", "src"]).code(1);
  run(&["-f", "license.txt", "nope.rs"]).code(1);
  run(&["-f", "license.txt", "--modify", "src"]).code(0);
  Ok(())
}
