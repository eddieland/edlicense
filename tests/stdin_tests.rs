//! Tests for `--stdin-filepath`: one file in on stdin, and out on stdout.

use std::fs;
use std::path::Path;

use assert_cmd::Command;
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const SOURCE: &str = "fn main() {}\n";
const FIXED: &str = "// Copyright (c) 2026 Test\n\nfn main() {}\n";
const OUTDATED: &str = "// Copyright (c) 2020 Test\n\nfn main() {}\n";

fn workspace() -> Result<TempDir, Box<dyn std::error::Error>> {
  let dir = TempDir::new()?;
  fs::write(dir.path().join("license.txt"), "Copyright (c) {{year}} Test\n")?;
  fs::write(dir.path().join(".edlicense.toml"), "license-file = \"license.txt\"\n")?;
  fs::write(dir.path().join(".licenseignore"), "vendor/\n")?;
  fs::create_dir(dir.path().join("src"))?;
  Ok(dir)
}

fn edlicense(dir: &Path, args: &[&str], stdin: impl Into<Vec<u8>>) -> assert_cmd::assert::Assert {
  let mut command = Command::new(assert_cmd::cargo::cargo_bin!("edlicense"));
  command
    .current_dir(dir)
    .env_remove("EDLICENSE_CONFIG")
    .env_remove("GLOBAL_LICENSE_IGNORE")
    .args(["--year", "2026"])
    .args(args)
    .write_stdin(stdin);
  command.assert()
}

fn stdout(assert: &assert_cmd::assert::Assert) -> String {
  String::from_utf8(assert.get_output().stdout.clone()).expect("UTF-8")
}

#[test]
fn modify_prints_the_whole_file_and_exits_0() -> TestResult {
  let dir = workspace()?;
  // -v must not add anything to the file
  for flag in ["--stdin-filepath", "--stdin-filename"] {
    let args = [flag, "src/new.rs", "--modify", "-v"];
    assert_eq!(stdout(&edlicense(dir.path(), &args, SOURCE).code(0)), FIXED);
    assert_eq!(stdout(&edlicense(dir.path(), &args, OUTDATED).code(0)), FIXED);
    assert_eq!(stdout(&edlicense(dir.path(), &args, FIXED).code(0)), FIXED);
  }
  assert!(!dir.path().join("src/new.rs").exists());
  Ok(())
}

#[test]
fn modify_echoes_files_it_does_not_check() -> TestResult {
  let dir = workspace()?;
  for path in ["vendor/lib.rs", "src/data.unknown", "vendor/not/there/yet.rs"] {
    let assert = edlicense(dir.path(), &["--stdin-filepath", path, "--modify"], SOURCE).code(0);
    assert_eq!(stdout(&assert), SOURCE, "{path}");
  }
  let args = ["--stdin-filepath", "a.rs", "--modify", "--ignore", "*.rs"];
  assert_eq!(stdout(&edlicense(dir.path(), &args, SOURCE).code(0)), SOURCE);
  let args = ["--stdin-filepath", "a.rs", "--modify", "--exclude-ext", "rs"];
  assert_eq!(stdout(&edlicense(dir.path(), &args, SOURCE).code(0)), SOURCE);
  Ok(())
}

#[test]
fn modify_keeps_crlf_bom_and_shebang() -> TestResult {
  let dir = workspace()?;
  let args = ["--stdin-filepath", "a.sh", "--modify"];
  let assert = edlicense(dir.path(), &args, "\u{FEFF}#!/bin/sh\r\nls\r\n").code(0);
  assert_eq!(
    stdout(&assert),
    "\u{FEFF}#!/bin/sh\r\n\r\n# Copyright (c) 2026 Test\r\n\r\nls\r\n"
  );
  Ok(())
}

#[test]
fn the_file_on_disk_is_not_read_or_written() -> TestResult {
  let dir = workspace()?;
  let path = dir.path().join("src/a.rs");
  fs::write(&path, "on disk\n")?;
  let args = ["--stdin-filepath", "src/a.rs", "--modify"];
  assert_eq!(stdout(&edlicense(dir.path(), &args, SOURCE).code(0)), FIXED);
  assert_eq!(fs::read_to_string(&path)?, "on disk\n");
  Ok(())
}

#[test]
fn check_exits_1_only_for_a_finding() -> TestResult {
  let dir = workspace()?;
  let args = ["--stdin-filepath", "src/a.rs"];
  let assert = edlicense(dir.path(), &args, SOURCE).code(1);
  assert!(stdout(&assert).contains("missing license header"));
  let assert = edlicense(dir.path(), &args, OUTDATED).code(1);
  assert!(stdout(&assert).contains("outdated year"));
  assert_eq!(stdout(&edlicense(dir.path(), &args, FIXED).code(0)), "");
  let args = ["--stdin-filepath", "vendor/a.rs"];
  assert_eq!(stdout(&edlicense(dir.path(), &args, SOURCE).code(0)), "");
  Ok(())
}

#[test]
fn check_can_print_json_and_a_diff() -> TestResult {
  let dir = workspace()?;
  let args = ["--stdin-filepath", "src/a.rs", "--output-format", "json", "--show-diff"];
  let assert = edlicense(dir.path(), &args, SOURCE).code(1);
  let output: serde_json::Value = serde_json::from_slice(&assert.get_output().stdout)?;
  assert_eq!(
    output["files"],
    serde_json::json!([{"path": "src/a.rs", "status": "missing"}])
  );
  assert!(String::from_utf8_lossy(&assert.get_output().stderr).contains("+// Copyright (c) 2026 Test"));
  Ok(())
}

/// Editors start tools from the home directory, the project or the file's
/// directory, and new files are not tracked by git.
#[test]
fn config_and_ignores_are_found_from_the_file_not_the_current_directory() -> TestResult {
  let dir = workspace()?;
  let elsewhere = TempDir::new()?;
  for git in [false, true] {
    if git {
      git2::Repository::init(dir.path())?;
    }
    for (path, expected) in [("src/new.rs", FIXED), ("vendor/new.rs", SOURCE)] {
      let path = dir.path().join(path);
      let path = path.to_str().expect("UTF-8 path");
      let assert = edlicense(elsewhere.path(), &["--stdin-filepath", path, "--modify"], SOURCE).code(0);
      assert_eq!(stdout(&assert), expected, "{path}, git: {git}");
    }
  }
  Ok(())
}

#[test]
fn check_agrees_with_a_check_of_the_file_on_disk() -> TestResult {
  let dir = workspace()?;
  let far_down = format!("{FIXED}{}// Copyright (c) 2019 Bob\n", "let x = 1;\n".repeat(900));
  fs::write(dir.path().join("spdx.txt"), "SPDX-License-Identifier: MIT\n")?;
  for (content, license, code) in [(far_down.as_str(), "license.txt", 0), (SOURCE, "spdx.txt", 1)] {
    fs::write(dir.path().join("src/a.rs"), content)?;
    edlicense(dir.path(), &["-f", license, "src/a.rs"], "").code(code);
    edlicense(dir.path(), &["-f", license, "--stdin-filepath", "src/a.rs"], content).code(code);
  }
  Ok(())
}

#[cfg(unix)]
#[test]
fn ignores_apply_through_a_symlink_to_a_directory_that_is_new() -> TestResult {
  let dir = workspace()?;
  git2::Repository::init(dir.path())?;
  let elsewhere = TempDir::new()?;
  let link = elsewhere.path().join("link");
  std::os::unix::fs::symlink(dir.path(), &link)?;
  let path = link.join("vendor/new/a.rs");
  let args = ["--stdin-filepath", path.to_str().expect("UTF-8 path"), "--modify"];
  assert_eq!(stdout(&edlicense(elsewhere.path(), &args, SOURCE).code(0)), SOURCE);
  Ok(())
}

#[test]
fn errors_exit_2_with_empty_stdout() -> TestResult {
  let dir = workspace()?;
  let run = |args: &[&str], stdin: &[u8]| {
    let assert = edlicense(dir.path(), args, stdin).code(2);
    assert_eq!(stdout(&assert), "", "{args:?}");
  };
  run(&["--stdin-filepath", "a.rs", "--modify"], &[0xff, 0xfe]);
  run(&["--stdin-filepath", "a.rs", "--modify", "-f", "nope.txt"], b"");
  run(&["--stdin-filepath", "a.rs", "--modify", "--no-config"], b"");
  run(
    &["--stdin-filepath", "a.rs", "--modify", "--output-format", "json"],
    b"",
  );
  run(&["--stdin-filepath", "a.rs", "src"], b"");
  Ok(())
}
