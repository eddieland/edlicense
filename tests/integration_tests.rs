mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::Result;
use common::{git_add_and_commit, init_git_repo, is_git_available, run_git};
use tempfile::tempdir;

// Helper function to create a test environment
fn setup_test_environment() -> Result<tempfile::TempDir> {
  let temp_dir = tempdir()?;

  // Create a license template
  let template_content = "Copyright (c) {{year}} Test Company\nAll rights reserved.";
  fs::write(temp_dir.path().join("license_template.txt"), template_content)?;

  // Create a test directory structure
  let src_dir = temp_dir.path().join("src");
  fs::create_dir_all(&src_dir)?;

  // Create some test files
  fs::write(
    src_dir.join("main.rs"),
    "fn main() {\n    println!(\"Hello, world!\");\n}",
  )?;
  fs::write(
    src_dir.join("lib.rs"),
    "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}",
  )?;

  // Create a file with an existing license
  let licensed_content = "// Copyright (c) 2024 Test Company\n// All rights reserved.\n\npub fn subtract(a: i32, b: i32) -> i32 {\n    a - b\n}";
  fs::write(src_dir.join("licensed.rs"), licensed_content)?;

  // Create a file with a shebang
  let shebang_content = "#!/usr/bin/env python3\n\ndef main():\n    print('Hello, world!')";
  let script_path = temp_dir.path().join("script.py");
  fs::write(&script_path, shebang_content)?;
  println!("Created Python script at: {:?}", script_path);

  // Create a directory to be ignored
  let vendor_dir = temp_dir.path().join("vendor");
  fs::create_dir_all(&vendor_dir)?;
  fs::write(vendor_dir.join("external.rs"), "fn external() {}")?;

  Ok(temp_dir)
}

// Helper function to run edlicense with the given arguments
fn run_edlicense(args: &[&str], current_dir: &Path) -> Result<(i32, String, String)> {
  // Cargo builds the binary for integration tests and tells us where it is
  // (this also handles the `.exe` suffix on Windows)
  let binary_path = Path::new(env!("CARGO_BIN_EXE_edlicense"));

  // Print the command we're about to run for debugging
  println!(
    "Running: {:?} with args: {:?} in dir: {:?}",
    binary_path, args, current_dir
  );

  // Run the binary with the provided arguments
  let output = Command::new(binary_path).args(args).current_dir(current_dir).output()?;

  let status = output.status.code().unwrap_or(-1);
  let stdout = String::from_utf8_lossy(&output.stdout).to_string();
  let stderr = String::from_utf8_lossy(&output.stderr).to_string();

  // Print the output for debugging
  println!("Status: {}", status);
  println!("Stdout: {}", stdout);
  println!("Stderr: {}", stderr);

  Ok((status, stdout, stderr))
}

#[test]
fn test_add_license() -> Result<()> {
  let temp_dir = setup_test_environment()?;

  // Run edlicense to add licenses
  // Use -vvv for trace-level output which includes per-file processing messages
  let args = &[
    "--modify",
    "--year=2025",
    "--license-file",
    "license_template.txt",
    "-vvv",
    "src",
    "script.py",
  ];

  let (status, _stdout, stderr) = run_edlicense(args, temp_dir.path())?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // Check that the files were processed (trace-level output)
  assert!(stderr.contains("Rendering template"));

  // Check that the licenses were added
  let main_content = fs::read_to_string(temp_dir.path().join("src/main.rs"))?;
  assert!(main_content.contains("// Copyright (c)"));
  assert!(main_content.contains("Test Company"));

  let lib_content = fs::read_to_string(temp_dir.path().join("src/lib.rs"))?;
  assert!(lib_content.contains("// Copyright (c)"));

  // Check that the year was updated in the licensed file
  let licensed_content = fs::read_to_string(temp_dir.path().join("src/licensed.rs"))?;
  assert!(!licensed_content.contains("2024"));
  assert!(licensed_content.contains("2025"));

  // Check that the shebang was preserved
  let script_content = fs::read_to_string(temp_dir.path().join("script.py"))?;
  println!("Script content after processing:\n{}", script_content);
  assert!(script_content.starts_with("#!/usr/bin/env python3"));
  assert!(script_content.contains("# Copyright (c)"));

  Ok(())
}

#[test]
fn test_dry_run_mode() -> Result<()> {
  let temp_dir = setup_test_environment()?;

  // Run edlicense in dry run mode
  let args = &["--dry-run", "--license-file", "license_template.txt", "src"];

  let (status, stdout, _stderr) = run_edlicense(args, temp_dir.path())?;

  // Check that the command failed (because some files don't have licenses)
  assert_ne!(status, 0, "Command should have failed but succeeded");
  // Check that the output shows files missing license headers
  assert!(
    stdout.contains("missing license headers"),
    "Expected missing license message in stdout: {}",
    stdout
  );

  // Check that the files were not modified
  let main_content = fs::read_to_string(temp_dir.path().join("src/main.rs"))?;
  assert!(!main_content.contains("Copyright"));

  // Now add licenses to all files
  let add_args = &["--modify", "--license-file", "license_template.txt", "src"];

  let (add_status, _, _) = run_edlicense(add_args, temp_dir.path())?;
  assert_eq!(add_status, 0);

  // Run dry run mode again
  let (check_status, _, check_stderr) = run_edlicense(args, temp_dir.path())?;

  // This time it should succeed
  assert_eq!(check_status, 0, "Dry run command failed with stderr: {}", check_stderr);

  Ok(())
}

#[test]
fn test_ignore_patterns() -> Result<()> {
  let temp_dir = setup_test_environment()?;

  // Run edlicense with ignore patterns
  let args = &[
    "--modify",
    "--license-file",
    "license_template.txt",
    "--ignore",
    "vendor/**",
    "--verbose",
    ".",
  ];

  println!("Vendor directory path: {:?}", temp_dir.path().join("vendor"));

  let (status, _stdout, stderr) = run_edlicense(args, temp_dir.path())?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // Print the ignore patterns and check if the vendor directory was ignored
  println!("Ignore patterns: {:?}", args);
  println!("Stderr content: {}", stderr);

  // Check if the vendor directory was ignored
  let vendor_content = fs::read_to_string(temp_dir.path().join("vendor/external.rs"))?;
  println!("Vendor file content: {}", vendor_content);

  // For now, let's just check that the vendor file was not modified
  assert!(!vendor_content.contains("Copyright"));

  // Check that the vendor file was not modified
  let vendor_content = fs::read_to_string(temp_dir.path().join("vendor/external.rs"))?;
  assert!(!vendor_content.contains("Copyright"));

  Ok(())
}

#[test]
fn test_preserve_years() -> Result<()> {
  let temp_dir = setup_test_environment()?;

  // Run edlicense with preserve-years flag
  let args = &[
    "--modify",
    "--license-file",
    "license_template.txt",
    "--preserve-years",
    "src",
  ];

  let (status, _stdout, stderr) = run_edlicense(args, temp_dir.path())?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // Check that the year was preserved in the licensed file
  let licensed_content = fs::read_to_string(temp_dir.path().join("src/licensed.rs"))?;
  assert!(licensed_content.contains("2024"));
  assert!(!licensed_content.contains("2025"));

  Ok(())
}

#[test]
fn test_custom_year() -> Result<()> {
  let temp_dir = setup_test_environment()?;

  // Run edlicense with a custom year
  let args = &[
    "--modify",
    "--license-file",
    "license_template.txt",
    "--year",
    "2030",
    "src",
  ];

  let (status, _stdout, stderr) = run_edlicense(args, temp_dir.path())?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // Check that the custom year was used
  let main_content = fs::read_to_string(temp_dir.path().join("src/main.rs"))?;
  assert!(main_content.contains("2030"));

  // Check that the year was updated in the licensed file
  let licensed_content = fs::read_to_string(temp_dir.path().join("src/licensed.rs"))?;
  assert!(!licensed_content.contains("2024"));
  assert!(licensed_content.contains("2030"));

  Ok(())
}

#[test]
fn test_git_only_from_subdirectory() -> Result<()> {
  // Skip test if git is not available
  if !is_git_available() {
    println!("Skipping git test because git command is not available");
    return Ok(());
  }

  let temp_dir = tempdir()?;
  init_git_repo(temp_dir.path())?;

  // Create a license template at the repo root
  let template_content = "Copyright (c) {{year}} Test Company\nAll rights reserved.";
  fs::write(temp_dir.path().join("license_template.txt"), template_content)?;

  // Create a subdirectory structure
  fs::create_dir_all(temp_dir.path().join("src/nested"))?;

  // Create test files at different levels
  fs::write(temp_dir.path().join("root.rs"), "fn root() {}")?;
  fs::write(temp_dir.path().join("src/lib.rs"), "fn lib() {}")?;
  fs::write(temp_dir.path().join("src/nested/module.rs"), "fn module() {}")?;

  // Add and commit all files
  git_add_and_commit(temp_dir.path(), ".", "Initial commit")?;

  // Run edlicense from the src/nested subdirectory with --git-only
  // Use **/*.rs pattern to match all Rust files across the repo
  let subdir = temp_dir.path().join("src/nested");
  let repo_root = temp_dir.path().to_string_lossy().to_string();
  let args = &[
    "--modify",
    "--git-only=true",
    "--year=2025",
    "--license-file",
    "../../license_template.txt",
    "--verbose",
    &format!("{}/**/*.rs", repo_root),
  ];

  let (status, _stdout, stderr) = run_edlicense(args, &subdir)?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // Verify all .rs files at different levels got license headers
  // (This proves paths resolve correctly even when CWD is a subdirectory)
  let root_content = fs::read_to_string(temp_dir.path().join("root.rs"))?;
  assert!(
    root_content.contains("Copyright (c)"),
    "root.rs should have license header but has:\n{}",
    root_content
  );

  let lib_content = fs::read_to_string(temp_dir.path().join("src/lib.rs"))?;
  assert!(
    lib_content.contains("Copyright (c)"),
    "src/lib.rs should have license header but has:\n{}",
    lib_content
  );

  let module_content = fs::read_to_string(temp_dir.path().join("src/nested/module.rs"))?;
  assert!(
    module_content.contains("Copyright (c)"),
    "src/nested/module.rs should have license header but has:\n{}",
    module_content
  );

  Ok(())
}

/// Test that glob patterns with `..` segments work correctly when running
/// from a subdirectory in git-only mode.
///
/// This verifies that patterns like `../other/**/*.rs` are normalized correctly
/// when prefixed with the workspace-relative CWD (e.g., `src/nested/../other`
/// becomes `src/other`).
#[test]
fn test_git_only_glob_with_parent_dir_segments() -> Result<()> {
  // Skip test if git is not available
  if !is_git_available() {
    println!("Skipping git test because git command is not available");
    return Ok(());
  }

  let temp_dir = tempdir()?;
  init_git_repo(temp_dir.path())?;

  // Create a license template at the repo root
  let template_content = "Copyright (c) {{year}} Test Company\nAll rights reserved.";
  fs::write(temp_dir.path().join("license_template.txt"), template_content)?;

  // Create sibling directories under src/
  fs::create_dir_all(temp_dir.path().join("src/nested"))?;
  fs::create_dir_all(temp_dir.path().join("src/other/deep"))?;

  // Create test files in both directories
  fs::write(temp_dir.path().join("src/nested/module.rs"), "fn module() {}")?;
  fs::write(temp_dir.path().join("src/other/sibling.rs"), "fn sibling() {}")?;
  fs::write(temp_dir.path().join("src/other/deep/nested.rs"), "fn nested() {}")?;

  // Add and commit all files
  git_add_and_commit(temp_dir.path(), ".", "Initial commit")?;

  // Run edlicense from the src/nested subdirectory with --git-only
  // Use a relative pattern with `..` to match files in the sibling directory
  let subdir = temp_dir.path().join("src/nested");
  let args = &[
    "--modify",
    "--git-only=true",
    "--year=2025",
    "--license-file",
    "../../license_template.txt",
    "--verbose",
    "../other/**/*.rs", // This pattern uses .. to reach the sibling directory
  ];

  let (status, _stdout, stderr) = run_edlicense(args, &subdir)?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // Verify the files in src/other/ got license headers
  // (This proves that ../other/**/*.rs was normalized correctly)
  let sibling_content = fs::read_to_string(temp_dir.path().join("src/other/sibling.rs"))?;
  assert!(
    sibling_content.contains("Copyright (c)"),
    "src/other/sibling.rs should have license header but has:\n{}",
    sibling_content
  );

  let nested_content = fs::read_to_string(temp_dir.path().join("src/other/deep/nested.rs"))?;
  assert!(
    nested_content.contains("Copyright (c)"),
    "src/other/deep/nested.rs should have license header but has:\n{}",
    nested_content
  );

  // Verify the file in src/nested/ was NOT modified (not matched by pattern)
  let module_content = fs::read_to_string(temp_dir.path().join("src/nested/module.rs"))?;
  assert!(
    !module_content.contains("Copyright (c)"),
    "src/nested/module.rs should NOT have license header but has:\n{}",
    module_content
  );

  Ok(())
}

/// Test that directory paths with `..` segments work correctly when running
/// from a subdirectory in git-only mode.
///
/// This verifies that patterns like `../other` (an existing directory) are
/// normalized correctly so that `src/nested/../other` becomes `src/other`
/// and matches git-tracked files in that directory.
#[test]
fn test_git_only_directory_with_parent_dir_segments() -> Result<()> {
  // Skip test if git is not available
  if !is_git_available() {
    println!("Skipping git test because git command is not available");
    return Ok(());
  }

  let temp_dir = tempdir()?;
  init_git_repo(temp_dir.path())?;

  // Create a license template at the repo root
  let template_content = "Copyright (c) {{year}} Test Company\nAll rights reserved.";
  fs::write(temp_dir.path().join("license_template.txt"), template_content)?;

  // Create sibling directories under src/
  fs::create_dir_all(temp_dir.path().join("src/nested"))?;
  fs::create_dir_all(temp_dir.path().join("src/other/deep"))?;

  // Create test files in both directories
  fs::write(temp_dir.path().join("src/nested/module.rs"), "fn module() {}")?;
  fs::write(temp_dir.path().join("src/other/sibling.rs"), "fn sibling() {}")?;
  fs::write(temp_dir.path().join("src/other/deep/nested.rs"), "fn nested() {}")?;

  // Add and commit all files
  git_add_and_commit(temp_dir.path(), ".", "Initial commit")?;

  // Run edlicense from the src/nested subdirectory with --git-only
  // Use a relative directory path with `..` to match files in the sibling
  // directory
  let subdir = temp_dir.path().join("src/nested");
  let args = &[
    "--modify",
    "--git-only=true",
    "--year=2025",
    "--license-file",
    "../../license_template.txt",
    "--verbose",
    "../other", // This is a directory path (not a glob) that uses .. to reach the sibling
  ];

  let (status, _stdout, stderr) = run_edlicense(args, &subdir)?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // Verify the files in src/other/ got license headers
  // (This proves that ../other was normalized correctly to src/other)
  let sibling_content = fs::read_to_string(temp_dir.path().join("src/other/sibling.rs"))?;
  assert!(
    sibling_content.contains("Copyright (c)"),
    "src/other/sibling.rs should have license header but has:\n{}",
    sibling_content
  );

  let nested_content = fs::read_to_string(temp_dir.path().join("src/other/deep/nested.rs"))?;
  assert!(
    nested_content.contains("Copyright (c)"),
    "src/other/deep/nested.rs should have license header but has:\n{}",
    nested_content
  );

  // Verify the file in src/nested/ was NOT modified (not matched by pattern)
  let module_content = fs::read_to_string(temp_dir.path().join("src/nested/module.rs"))?;
  assert!(
    !module_content.contains("Copyright (c)"),
    "src/nested/module.rs should NOT have license header but has:\n{}",
    module_content
  );

  Ok(())
}

/// Test that --ratchet with --modify only adds license headers to files
/// that have changed since the specified commit.
///
/// This verifies the ratchet workflow where developers can incrementally
/// add license headers to files they modify, without touching unchanged files.
#[test]
fn test_ratchet_with_modify() -> Result<()> {
  // Skip test if git is not available
  if !is_git_available() {
    println!("Skipping git test because git command is not available");
    return Ok(());
  }

  // 1. Create repo with files
  let temp_dir = tempdir()?;
  init_git_repo(temp_dir.path())?;

  // Create a license template
  let template_content = "Copyright (c) {{year}} Test Company\nAll rights reserved.";
  fs::write(temp_dir.path().join("license_template.txt"), template_content)?;

  // Create test files without license headers
  fs::create_dir_all(temp_dir.path().join("src"))?;
  fs::write(temp_dir.path().join("src/unchanged.rs"), "fn unchanged() {}\n")?;
  fs::write(temp_dir.path().join("src/to_modify.rs"), "fn to_modify() {}\n")?;
  fs::write(temp_dir.path().join("src/another_unchanged.rs"), "fn another() {}\n")?;

  // 2. Make initial commit
  git_add_and_commit(temp_dir.path(), ".", "Initial commit")?;

  // 3. Modify a file (simulating developer change)
  fs::write(
    temp_dir.path().join("src/to_modify.rs"),
    "fn to_modify() {\n    // Added some new logic\n    println!(\"Hello\");\n}\n",
  )?;

  // Stage the modified file
  common::run_git(temp_dir.path(), &["add", "src/to_modify.rs"])?;

  // 4. Run: edlicense --ratchet HEAD --modify
  // HEAD refers to the initial commit, so files changed since then will be processed
  let args = &[
    "--modify",
    "--ratchet",
    "HEAD",
    "--year=2025",
    "--license-file",
    "license_template.txt",
    "--verbose",
    "src",
  ];

  let (status, _stdout, stderr) = run_edlicense(args, temp_dir.path())?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // 5. Assert: only the changed file got a license header
  let modified_content = fs::read_to_string(temp_dir.path().join("src/to_modify.rs"))?;
  assert!(
    modified_content.contains("Copyright (c)"),
    "src/to_modify.rs should have license header but has:\n{}",
    modified_content
  );
  assert!(
    modified_content.contains("2025"),
    "License should contain year 2025 but has:\n{}",
    modified_content
  );

  // 6. Assert: unchanged files were not modified
  let unchanged_content = fs::read_to_string(temp_dir.path().join("src/unchanged.rs"))?;
  assert!(
    !unchanged_content.contains("Copyright"),
    "src/unchanged.rs should NOT have license header but has:\n{}",
    unchanged_content
  );

  let another_unchanged_content = fs::read_to_string(temp_dir.path().join("src/another_unchanged.rs"))?;
  assert!(
    !another_unchanged_content.contains("Copyright"),
    "src/another_unchanged.rs should NOT have license header but has:\n{}",
    another_unchanged_content
  );

  Ok(())
}

/// Test that --ratchet with --modify and --preserve-years only adds license headers
/// to files that have changed since the specified commit, while preserving existing
/// years in files that already have license headers.
///
/// This verifies the ratchet workflow with preserve-years where developers can
/// incrementally add license headers to files they modify, keeping the original
/// copyright year in files that already have headers.
#[test]
fn test_ratchet_with_modify_preserve_years() -> Result<()> {
  // Skip test if git is not available
  if !is_git_available() {
    println!("Skipping git test because git command is not available");
    return Ok(());
  }

  // 1. Create repo with files
  let temp_dir = tempdir()?;
  init_git_repo(temp_dir.path())?;

  // Create a license template
  let template_content = "Copyright (c) {{year}} Test Company\nAll rights reserved.";
  fs::write(temp_dir.path().join("license_template.txt"), template_content)?;

  // Create test files - some with existing license headers, some without
  fs::create_dir_all(temp_dir.path().join("src"))?;

  // File without license that will be modified
  fs::write(temp_dir.path().join("src/new_file.rs"), "fn new_file() {}\n")?;

  // File with existing license (year 2020) that will be modified
  let existing_license_content =
    "// Copyright (c) 2020 Test Company\n// All rights reserved.\n\nfn existing_file() {}\n";
  fs::write(temp_dir.path().join("src/existing_file.rs"), existing_license_content)?;

  // Files that won't be modified (should remain unchanged)
  fs::write(
    temp_dir.path().join("src/unchanged_no_license.rs"),
    "fn unchanged_no_license() {}\n",
  )?;
  let unchanged_with_license =
    "// Copyright (c) 2019 Test Company\n// All rights reserved.\n\nfn unchanged_with_license() {}\n";
  fs::write(
    temp_dir.path().join("src/unchanged_with_license.rs"),
    unchanged_with_license,
  )?;

  // 2. Make initial commit
  git_add_and_commit(temp_dir.path(), ".", "Initial commit")?;

  // 3. Modify files (simulating developer changes)
  // Modify the file without license
  fs::write(
    temp_dir.path().join("src/new_file.rs"),
    "fn new_file() {\n    // Added new functionality\n    println!(\"Hello\");\n}\n",
  )?;

  // Modify the file with existing license
  fs::write(
    temp_dir.path().join("src/existing_file.rs"),
    "// Copyright (c) 2020 Test Company\n// All rights reserved.\n\nfn existing_file() {\n    // Updated logic\n    println!(\"Updated\");\n}\n",
  )?;

  // Stage the modified files
  common::run_git(temp_dir.path(), &["add", "src/new_file.rs", "src/existing_file.rs"])?;

  // 4. Run: edlicense --ratchet HEAD --modify --preserve-years --year=2025
  let args = &[
    "--modify",
    "--ratchet",
    "HEAD",
    "--year=2025",
    "--preserve-years",
    "--license-file",
    "license_template.txt",
    "--verbose",
    "src",
  ];

  let (status, _stdout, stderr) = run_edlicense(args, temp_dir.path())?;

  // Check that the command succeeded
  assert_eq!(status, 0, "Command failed with stderr: {}", stderr);

  // 5. Assert: the modified file without license gets the new year (2025)
  let new_file_content = fs::read_to_string(temp_dir.path().join("src/new_file.rs"))?;
  assert!(
    new_file_content.contains("Copyright (c)"),
    "src/new_file.rs should have license header but has:\n{}",
    new_file_content
  );
  assert!(
    new_file_content.contains("2025"),
    "src/new_file.rs should have year 2025 but has:\n{}",
    new_file_content
  );

  // 6. Assert: the modified file with existing license preserves the original year (2020)
  let existing_file_content = fs::read_to_string(temp_dir.path().join("src/existing_file.rs"))?;
  assert!(
    existing_file_content.contains("Copyright (c)"),
    "src/existing_file.rs should have license header but has:\n{}",
    existing_file_content
  );
  assert!(
    existing_file_content.contains("2020"),
    "src/existing_file.rs should preserve year 2020 but has:\n{}",
    existing_file_content
  );
  assert!(
    !existing_file_content.contains("2025"),
    "src/existing_file.rs should NOT have year 2025 but has:\n{}",
    existing_file_content
  );

  // 7. Assert: unchanged files were not modified at all
  let unchanged_no_license_content = fs::read_to_string(temp_dir.path().join("src/unchanged_no_license.rs"))?;
  assert!(
    !unchanged_no_license_content.contains("Copyright"),
    "src/unchanged_no_license.rs should NOT have license header but has:\n{}",
    unchanged_no_license_content
  );

  let unchanged_with_license_content = fs::read_to_string(temp_dir.path().join("src/unchanged_with_license.rs"))?;
  assert!(
    unchanged_with_license_content.contains("2019"),
    "src/unchanged_with_license.rs should still have year 2019 but has:\n{}",
    unchanged_with_license_content
  );
  assert!(
    !unchanged_with_license_content.contains("2025"),
    "src/unchanged_with_license.rs should NOT have year 2025 but has:\n{}",
    unchanged_with_license_content
  );

  Ok(())
}

// With `license-file` in the config, `edlicense` needs no arguments, and the path means the same from a subdirectory.
#[test]
fn test_license_file_from_config_needs_no_arguments() -> Result<()> {
  if !is_git_available() {
    println!("Skipping git test because git command is not available");
    return Ok(());
  }

  let temp_dir = setup_test_environment()?;
  init_git_repo(temp_dir.path())?;
  fs::write(
    temp_dir.path().join(".edlicense.toml"),
    "license-file = \"license_template.txt\"\n",
  )?;
  run_git(temp_dir.path(), &["add", "."])?;

  let (status, stdout, stderr) = run_edlicense(&[], temp_dir.path())?;
  assert_eq!(status, 1, "stderr: {stderr}");
  assert!(stdout.contains("main.rs"));
  assert!(stdout.contains("external.rs"));

  // From a subdirectory, only that directory is changed.
  let (status, _, stderr) = run_edlicense(&["--modify"], &temp_dir.path().join("src"))?;
  assert_eq!(status, 0, "stderr: {stderr}");
  assert!(fs::read_to_string(temp_dir.path().join("src/main.rs"))?.contains("Test Company"));
  assert!(!fs::read_to_string(temp_dir.path().join("vendor/external.rs"))?.contains("Test Company"));

  Ok(())
}

#[test]
fn test_license_file_flag_overrides_config() -> Result<()> {
  let temp_dir = setup_test_environment()?;
  fs::write(
    temp_dir.path().join(".edlicense.toml"),
    "license-file = \"missing.txt\"\n",
  )?;

  let (status, _, stderr) = run_edlicense(&["--modify"], temp_dir.path())?;
  assert_eq!(status, 1);
  assert!(stderr.contains("missing.txt"), "stderr: {stderr}");

  let (status, _, stderr) = run_edlicense(&["--modify", "--license-file", "license_template.txt"], temp_dir.path())?;
  assert_eq!(status, 0, "stderr: {stderr}");

  Ok(())
}

#[test]
fn test_no_license_file_is_an_error() -> Result<()> {
  let temp_dir = setup_test_environment()?;
  let (status, _, stderr) = run_edlicense(&["src"], temp_dir.path())?;
  assert_eq!(status, 1);
  assert!(stderr.contains("--license-file"), "stderr: {stderr}");
  Ok(())
}

#[test]
fn test_missing_path_is_an_error() -> Result<()> {
  let temp_dir = setup_test_environment()?;
  let license = &["--license-file", "license_template.txt"];

  let (status, _, stderr) = run_edlicense(
    &[license, &["src/licensed.rs", "nope.rs"][..]].concat(),
    temp_dir.path(),
  )?;
  assert_eq!(status, 1);
  assert!(stderr.contains("nope.rs"), "stderr: {stderr}");
  assert!(!stderr.contains("licensed.rs"), "stderr: {stderr}");

  // A glob may match nothing.
  let (status, stdout, _) = run_edlicense(&[license, &["src/*.nope"][..]].concat(), temp_dir.path())?;
  assert_eq!(status, 0);
  assert!(stdout.contains("No files to check"));

  Ok(())
}
