//! CLI tests for strict (content-based) license detection.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use anyhow::Result;
use assert_cmd::cargo;
use tempfile::{TempDir, tempdir};

const LICENSE: &str = "Copyright (c) {{year}} Test Company\n\nLicensed under the Example License (v1.0);\n  * don't copy \"this\" -- ever.\nSee <https://example.com/license?a=1&b=2> for details.\n";

/// Every file type with a built-in comment style.
const BUILTIN_FILES: &[&str] = &[
  "a.c",
  "a.h",
  "a.gv",
  "a.java",
  "a.scala",
  "a.kt",
  "a.kts",
  "a.js",
  "a.mjs",
  "a.cjs",
  "a.jsx",
  "a.tsx",
  "a.css",
  "a.scss",
  "a.sass",
  "a.ts",
  "a.cc",
  "a.cpp",
  "a.cs",
  "a.go",
  "a.hcl",
  "a.hh",
  "a.hpp",
  "a.m",
  "a.mm",
  "a.proto",
  "a.rs",
  "a.swift",
  "a.dart",
  "a.groovy",
  "a.v",
  "a.sv",
  "a.py",
  "a.sh",
  "a.yaml",
  "a.yml",
  "a.rb",
  "a.tcl",
  "a.tf",
  "a.bzl",
  "a.pl",
  "a.pp",
  "a.toml",
  "a.el",
  "a.lisp",
  "a.erl",
  "a.hs",
  "a.sql",
  "a.sdl",
  "a.html",
  "a.xml",
  "a.vue",
  "a.wxi",
  "a.wxl",
  "a.wxs",
  "a.php",
  "a.j2",
  "a.ml",
  "a.mli",
  "a.mll",
  "a.mly",
  "CMakeLists.txt",
  "a.cmake",
  "a.cmake.in",
  "Dockerfile",
  "a.dockerfile",
];

/// Creates a workspace with a license template, an empty config file and an empty
/// `src` directory.
fn setup(license: &str) -> Result<TempDir> {
  let dir = tempdir()?;
  fs::write(dir.path().join("license.txt"), license)?;
  fs::write(dir.path().join("config.toml"), "")?;
  fs::create_dir(dir.path().join("src"))?;
  Ok(dir)
}

fn edlicense(dir: &Path, args: &[&str]) -> Result<Output> {
  let output = Command::new(cargo::cargo_bin!("edlicense"))
    .args([
      "--license-file=license.txt",
      "--config=config.toml",
      "--git-only=false",
      "--year=2025",
    ])
    .args(args)
    .arg("src")
    .current_dir(dir)
    .env_remove("GLOBAL_LICENSE_IGNORE")
    .output()?;
  println!("{args:?}: {output:#?}");
  Ok(output)
}

/// Reads every file below `dir`, by path.
fn read_files(dir: &Path) -> Result<BTreeMap<PathBuf, String>> {
  let mut files = BTreeMap::new();
  for entry in fs::read_dir(dir)? {
    let path = entry?.path();
    if path.is_dir() {
      files.extend(read_files(&path)?);
    } else {
      files.insert(path.clone(), fs::read_to_string(&path)?);
    }
  }
  Ok(files)
}

/// Runs `--strict --modify` twice, checks that the second run changes nothing and
/// that a check then passes, and returns the resulting files.
fn assert_modify_is_idempotent(dir: &Path) -> Result<BTreeMap<PathBuf, String>> {
  let src = dir.join("src");
  let before = read_files(&src)?;
  assert!(edlicense(dir, &["--strict", "--modify"])?.status.success());
  let first = read_files(&src)?;
  assert!(edlicense(dir, &["--strict", "--modify"])?.status.success());
  let second = read_files(&src)?;

  for (name, content) in &first {
    assert_ne!(content, &before[name], "{name:?} got no header");
    assert_eq!(content.matches("Copyright (c) 2025").count(), 1, "{name:?}:\n{content}");
    assert_eq!(content, &second[name], "{name:?} changed in the second run");
  }
  assert!(edlicense(dir, &["--strict"])?.status.success());
  Ok(first)
}

#[test]
fn test_modify_twice_with_every_builtin_comment_style() -> Result<()> {
  let dir = setup(LICENSE)?;
  let src = dir.path().join("src");
  let contents = [
    ("plain", "body\n"),
    ("crlf", "body\r\nmore\r\n"),
    ("bom", "\u{FEFF}body\n"),
    ("shebang", "#!/usr/bin/env thing\nbody\n"),
    ("empty", ""),
  ];
  for (kind, content) in contents {
    fs::create_dir(src.join(kind))?;
    for name in BUILTIN_FILES {
      fs::write(src.join(kind).join(name), content)?;
    }
  }
  let files = assert_modify_is_idempotent(dir.path())?;
  assert_eq!(files.len(), BUILTIN_FILES.len() * contents.len());
  Ok(())
}

#[test]
fn test_modify_twice_with_word_comment_prefixes() -> Result<()> {
  let dir = setup(LICENSE)?;
  fs::write(
    dir.path().join("config.toml"),
    concat!(
      "[comment-styles]\n",
      "bat = { middle = \"REM \" }\n",
      "f = { middle = \"C \" }\n",
      "pod = { top = \"=begin\", middle = \"\", bottom = \"=end\" }\n",
      "[filenames]\n",
      "\"configure.ac\" = { middle = \"dnl \" }\n",
    ),
  )?;
  for name in ["a.bat", "a.f", "a.pod", "configure.ac", "a.rs"] {
    fs::write(dir.path().join("src").join(name), "body\n")?;
  }
  let files = assert_modify_is_idempotent(dir.path())?;
  let batch = &files[&dir.path().join("src/a.bat")];
  assert!(batch.starts_with("REM Copyright (c) 2025 Test Company\nREM\nREM Licensed"));
  Ok(())
}

#[test]
fn test_modify_twice_with_license_over_2000_bytes() -> Result<()> {
  let clauses: String = (0..60)
    .map(|i| format!("Clause {i} of the license text goes here and is long.\n"))
    .collect();
  assert!(clauses.len() > 3000);
  let dir = setup(&format!("Copyright (c) {{{{year}}}} Test Company\n{clauses}"))?;
  fs::write(dir.path().join("src/a.rs"), "fn main() {}\n")?;
  assert_modify_is_idempotent(dir.path())?;
  Ok(())
}

#[test]
fn test_strict_check_with_multibyte_char_at_check_length() -> Result<()> {
  let dir = setup(LICENSE)?;
  // Byte 2000 is the second byte of an "é"
  let content = format!("// {}{}\n", "x".repeat(1996), "é".repeat(20));
  assert!(!content.is_char_boundary(2000));
  fs::write(dir.path().join("src/a.rs"), content)?;

  let output = edlicense(dir.path(), &["--strict"])?;
  assert_eq!(output.status.code(), Some(1));
  assert!(String::from_utf8_lossy(&output.stdout).contains("1 missing"));
  assert_modify_is_idempotent(dir.path())?;
  Ok(())
}

#[test]
fn test_strict_adds_header_above_a_different_one() -> Result<()> {
  let dir = setup(LICENSE)?;
  let original = "// Copyright (c) 2025 Someone Else\n\nfn main() {}\n";
  fs::write(dir.path().join("src/a.rs"), original)?;

  assert_eq!(edlicense(dir.path(), &[])?.status.code(), Some(0));
  assert_eq!(edlicense(dir.path(), &["--strict"])?.status.code(), Some(1));

  assert!(edlicense(dir.path(), &["--strict", "--modify"])?.status.success());
  let content = fs::read_to_string(dir.path().join("src/a.rs"))?;
  assert!(content.starts_with("// Copyright (c) 2025 Test Company\n"));
  assert!(content.ends_with(original));
  Ok(())
}

/// Checks that `--modify` refuses to add the header, and leaves the file as it is.
fn assert_modify_refuses(dir: &Path, args: &[&str]) -> Result<()> {
  let file = dir.join("src/a.rs");
  fs::write(&file, "fn main() {}\n")?;
  let output = edlicense(dir, args)?;
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(stderr.contains("a.rs"), "{stderr}");
  assert!(stderr.contains("Not adding the license header"), "{stderr}");
  assert_eq!(fs::read_to_string(&file)?, "fn main() {}\n");
  Ok(())
}

#[test]
fn test_modify_refuses_header_it_would_not_recognize() -> Result<()> {
  // The end of the header is past the part of the file that is read to check it.
  // The default detection only needs its first line.
  let dir = setup(&format!("{LICENSE}{}", "One more clause.\n".repeat(600)))?;
  assert_modify_refuses(dir.path(), &["--strict", "--modify"])?;
  edlicense(dir.path(), &["--modify"])?;
  assert!(fs::read_to_string(dir.path().join("src/a.rs"))?.starts_with("// Copyright"));

  // The default detection needs the word "copyright", strict detection does not
  let dir = setup("SPDX-License-Identifier: MIT\n")?;
  assert_modify_refuses(dir.path(), &["--modify"])?;
  edlicense(dir.path(), &["--strict", "--modify"])?;
  assert!(fs::read_to_string(dir.path().join("src/a.rs"))?.starts_with("// SPDX"));
  Ok(())
}
