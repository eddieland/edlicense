//! `--modify` may add a header or change a year, but must never lose any other
//! part of a file.

use std::fs;
use std::path::Path;

use assert_cmd::Command;
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn workspace() -> Result<TempDir, Box<dyn std::error::Error>> {
  let dir = TempDir::new()?;
  fs::write(dir.path().join("license.txt"), "Copyright (c) {{year}} Test\n")?;
  fs::create_dir(dir.path().join("src"))?;
  Ok(dir)
}

fn modify(dir: &Path, paths: &[&str]) -> assert_cmd::assert::Assert {
  modify_with(dir, "--git-only=false", paths)
}

fn modify_with(dir: &Path, git_only: &str, paths: &[&str]) -> assert_cmd::assert::Assert {
  Command::new(assert_cmd::cargo::cargo_bin!("edlicense"))
    .current_dir(dir)
    .env_remove("EDLICENSE_CONFIG")
    .env_remove("GLOBAL_LICENSE_IGNORE")
    .args([
      "-f",
      "license.txt",
      "--year",
      "2026",
      git_only,
      "--no-config",
      "--modify",
    ])
    .args(paths)
    .assert()
}

/// Files that need a change but are not valid UTF-8 are left alone, byte for
/// byte, with a warning.
#[test]
fn invalid_utf8_is_never_cut_off() -> TestResult {
  let mut at_read_limit = vec![b'a'; 8191];
  at_read_limit.push(0xc3);
  let mut past_read_limit = b"fn a() {}\n".repeat(1000);
  past_read_limit.extend(b"// caf\xe9\nfn b() {}\n");

  let cases: [(&str, &[u8]); 6] = [
    ("no header", b"fn a() {}\n// caf\xe9\nfn b() {}\n"),
    ("old year", b"// Copyright (c) 2020 Test\n// caf\xe9\nfn b() {}\n"),
    ("invalid first line", b"// caf\xe9 fn a() {}"),
    ("cut character at the end", b"fn a() {}\n// caf\xc3"),
    ("cut character at the read limit", &at_read_limit),
    ("past the read limit", &past_read_limit),
  ];
  for (name, content) in cases {
    let dir = workspace()?;
    let path = dir.path().join("src/a.rs");
    fs::write(&path, content)?;
    let assert = modify(dir.path(), &["src/a.rs"]).code(0);
    assert!(fs::read(&path)? == content, "{name}: the file was changed");
    let stderr = String::from_utf8_lossy(&assert.get_output().stderr).into_owned();
    assert!(stderr.contains("Not changing the file"), "{name}: {stderr}");
    assert!(stderr.contains("UTF-8"), "{name}: {stderr}");
  }
  Ok(())
}

/// With nothing to change, invalid UTF-8 is not a problem.
#[test]
fn invalid_utf8_with_a_current_header_is_ok() -> TestResult {
  let dir = workspace()?;
  let path = dir.path().join("src/a.rs");
  let content = b"// Copyright (c) 2026 Test\n// caf\xe9\nfn b() {}\n";
  fs::write(&path, content)?;
  let assert = modify(dir.path(), &["src/a.rs"]).code(0);
  assert_eq!(fs::read(&path)?, content);
  assert!(String::from_utf8_lossy(&assert.get_output().stdout).contains("1 OK"));
  assert!(!String::from_utf8_lossy(&assert.get_output().stderr).contains("WARN"));
  Ok(())
}

/// A character that spans the read limit is not invalid.
#[test]
fn a_character_across_the_read_limit_is_kept() -> TestResult {
  let dir = workspace()?;
  let path = dir.path().join("src/a.rs");
  let content = format!("{}é\nend\n", "a".repeat(8191));
  fs::write(&path, &content)?;
  modify(dir.path(), &["src/a.rs"]).code(0);
  assert_eq!(
    fs::read_to_string(&path)?,
    format!("// Copyright (c) 2026 Test\n\n{content}")
  );
  Ok(())
}

/// The same file under two spellings used to be written by two threads at once,
/// which could empty it or add two headers. Each run hit some of these files.
#[test]
fn overlapping_paths_change_each_file_once() -> TestResult {
  let dir = workspace()?;
  let absolute = dir.path().join("src");
  let absolute = absolute.to_str().ok_or("not UTF-8")?;
  let content = "fn a() {}\nfn b() {}\n";
  let expected = format!("// Copyright (c) 2026 Test\n\n{content}");

  for paths in [
    &[".", "src"][..],
    &["src", "./src"][..],
    &["src", absolute][..],
    &["src", "src/../src"][..],
    &["src/*.rs", "./src/*.rs"][..],
  ] {
    for i in 0..1000 {
      fs::write(dir.path().join(format!("src/f{i}.rs")), content)?;
    }
    let assert = modify(dir.path(), paths).code(0);
    for i in 0..1000 {
      let actual = fs::read_to_string(dir.path().join(format!("src/f{i}.rs")))?;
      assert_eq!(actual, expected, "{paths:?}: f{i}.rs");
    }
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    assert!(stdout.contains("Summary: 1000 OK"), "{paths:?}: {stdout}");
  }
  Ok(())
}

/// Two names for one file, here with git-only mode on and off.
#[cfg(unix)]
#[test]
fn hard_links_are_changed_once() -> TestResult {
  let content = "fn a() {}\nfn b() {}\n";
  let expected = format!("// Copyright (c) 2026 Test\n\n{content}");

  for git_only in ["--git-only=false", "--git-only=true"] {
    let dir = workspace()?;
    fs::create_dir(dir.path().join("other"))?;
    for i in 0..1000 {
      let path = dir.path().join(format!("src/f{i}.rs"));
      fs::write(&path, content)?;
      fs::hard_link(&path, dir.path().join(format!("other/f{i}.rs")))?;
    }
    let repository = git2::Repository::init(dir.path())?;
    let mut index = repository.index()?;
    index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
    index.write()?;

    let assert = modify_with(dir.path(), git_only, &["."]).code(0);
    for i in 0..1000 {
      for name in ["src", "other"] {
        let actual = fs::read_to_string(dir.path().join(format!("{name}/f{i}.rs")))?;
        assert_eq!(actual, expected, "{git_only}: {name}/f{i}.rs");
      }
    }
    let stdout = String::from_utf8_lossy(&assert.get_output().stdout).into_owned();
    assert!(stdout.contains("Summary: 1000 OK"), "{git_only}: {stdout}");
  }
  Ok(())
}

/// If one name of a file is ignored, the other one still counts, in any order.
#[cfg(unix)]
#[test]
fn an_ignored_name_does_not_hide_the_file() -> TestResult {
  for paths in [["link", "src"], ["src", "link"]] {
    let dir = workspace()?;
    std::os::unix::fs::symlink("src", dir.path().join("link"))?;
    fs::write(dir.path().join("src/a.rs"), "fn a() {}\n")?;
    let args = ["-i", "link", paths[0], paths[1]];
    modify(dir.path(), &args).code(0);
    assert_eq!(
      fs::read_to_string(dir.path().join("src/a.rs"))?,
      "// Copyright (c) 2026 Test\n\nfn a() {}\n",
      "{paths:?}"
    );
  }
  Ok(())
}

#[cfg(unix)]
#[test]
fn a_symlinked_directory_is_the_same_directory() -> TestResult {
  let dir = workspace()?;
  std::os::unix::fs::symlink("src", dir.path().join("link"))?;
  fs::write(dir.path().join("src/a.rs"), "fn a() {}\n")?;
  let assert = modify(dir.path(), &["link", "src"]).code(0);
  assert_eq!(
    fs::read_to_string(dir.path().join("src/a.rs"))?,
    "// Copyright (c) 2026 Test\n\nfn a() {}\n"
  );
  assert!(String::from_utf8_lossy(&assert.get_output().stdout).contains("Summary: 1 OK"));
  Ok(())
}

/// A tracked file that was replaced by a symlink is skipped. The file that it
/// points to is not.
#[cfg(unix)]
#[test]
fn a_symlink_does_not_hide_its_target() -> TestResult {
  let dir = workspace()?;
  let link = dir.path().join("a.rs");
  fs::write(&link, "fn a() {}\n")?;
  fs::write(dir.path().join("src/b.rs"), "fn b() {}\n")?;
  let repository = git2::Repository::init(dir.path())?;
  let mut index = repository.index()?;
  index.add_all(["*"], git2::IndexAddOption::DEFAULT, None)?;
  index.write()?;
  fs::remove_file(&link)?;
  std::os::unix::fs::symlink("src/b.rs", &link)?;

  modify_with(dir.path(), "--git-only=true", &["."]).code(0);
  assert_eq!(
    fs::read_to_string(dir.path().join("src/b.rs"))?,
    "// Copyright (c) 2026 Test\n\nfn b() {}\n"
  );
  Ok(())
}
