//! # File Collector Module
//!
//! This module provides utilities for collecting files from directories,
//! pattern matching, and path normalization.

use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use rayon::prelude::*;
use tracing::debug;

/// Pattern matcher for file collection.
pub enum PatternMatcher {
  /// Matches any file
  Any,
  /// Matches a specific file path
  File(PathBuf),
  /// Matches files under a directory
  Dir(PathBuf),
  /// Matches files using a glob pattern
  Glob(glob::Pattern),
}

/// File collector for pattern matching and directory traversal.
///
/// The `FileCollector` handles:
/// - Building pattern matchers from user-provided patterns
/// - Traversing directories to collect files
/// - Path normalization and resolution
pub struct FileCollector {
  /// Root of the workspace
  workspace_root: PathBuf,

  /// Directories that could not be read, and why
  errors: Mutex<Vec<(PathBuf, String)>>,
}

impl FileCollector {
  /// Creates a new FileCollector with the specified workspace root.
  ///
  /// # Parameters
  ///
  /// * `workspace_root` - The root directory of the workspace
  pub const fn new(workspace_root: PathBuf) -> Self {
    Self {
      workspace_root,
      errors: Mutex::new(Vec::new()),
    }
  }

  /// Records a path that could not be read while looking for files.
  pub(super) fn record_error(&self, path: &Path, error: &dyn std::fmt::Display) {
    let mut errors = self.errors.lock().expect("mutex poisoned");
    errors.push((path.to_path_buf(), error.to_string()));
  }

  /// Takes the errors recorded so far.
  pub(super) fn take_errors(&self) -> Vec<(PathBuf, String)> {
    std::mem::take(&mut *self.errors.lock().expect("mutex poisoned"))
  }

  /// Builds pattern matchers from user-provided patterns.
  ///
  /// # Parameters
  ///
  /// * `patterns` - A slice of pattern strings (file paths, directory paths, or globs)
  /// * `current_dir` - The current working directory
  ///
  /// # Returns
  ///
  /// A vector of PatternMatcher instances.
  pub fn build_pattern_matchers(&self, patterns: &[String], current_dir: &Path) -> Result<Vec<PatternMatcher>> {
    build_pattern_matchers(patterns, current_dir, &self.workspace_root)
  }

  /// Checks if a path matches any of the given pattern matchers.
  ///
  /// # Parameters
  ///
  /// * `path` - The path to check
  /// * `matchers` - The pattern matchers to check against
  ///
  /// # Returns
  ///
  /// `true` if the path matches any pattern, `false` otherwise.
  pub fn matches_any_pattern(&self, path: &Path, matchers: &[PatternMatcher]) -> bool {
    matches_any_pattern(path, matchers)
  }

  /// Traverses a directory recursively and collects all files.
  ///
  /// # Parameters
  ///
  /// * `dir` - The directory to traverse
  ///
  /// # Returns
  ///
  /// A vector of file paths found in the directory.
  pub fn traverse_directory(&self, dir: &Path) -> Result<Vec<PathBuf>> {
    // Pre-allocate vectors for better performance
    let mut all_files = Vec::with_capacity(1000);

    // Directory traversal with optimized memory usage
    let mut dirs_to_process = std::collections::VecDeque::with_capacity(100);
    dirs_to_process.push_back(dir.to_path_buf());

    // Process directories in batches for better performance
    debug!("Scanning directory: {}", dir.display());
    let start_time = std::time::Instant::now();

    while let Some(current_dir) = dirs_to_process.pop_front() {
      let read_dir_result = std::fs::read_dir(&current_dir);
      if let Err(e) = read_dir_result {
        tracing::warn!("Error reading directory {}: {}", current_dir.display(), e);
        self.record_error(&current_dir, &e);
        continue;
      }

      let entries = read_dir_result.expect("Valid read_dir");
      for entry in entries {
        let entry = match entry {
          Ok(entry) => entry,
          Err(e) => {
            tracing::warn!("Error reading directory {}: {}", current_dir.display(), e);
            self.record_error(&current_dir, &e);
            continue;
          }
        };
        let name = entry.file_name();
        let path = entry.path();

        // Skip .git entries: directories (regular repos) and files (worktrees).
        if name == ".git" {
          continue;
        }

        // Prefer cached dirent file type to avoid extra syscalls where possible.
        if let Ok(file_type) = entry.file_type() {
          if file_type.is_dir() {
            // Skip nested git repositories and worktrees. A directory
            // containing a .git entry (directory or file) is a separate
            // repo and should not have its files mixed into the parent.
            if path.join(".git").exists() {
              continue;
            }
            dirs_to_process.push_back(path);
          } else if file_type.is_file() {
            all_files.push(path);
          }
        }
      }
    }

    debug!(
      "Found {} files in {}ms",
      all_files.len(),
      start_time.elapsed().as_millis()
    );

    Ok(all_files)
  }
}

/// Removes all but the first name of each file, so that no file is processed
/// twice. Names differ through spelling (`src/main.rs` and `./src/main.rs`),
/// symlinked directories, and hard links.
///
/// A file that is itself a symlink always stays. It is skipped later on, so it
/// must not take the place of the file that it points to.
pub(super) fn deduplicate_files(files: Vec<PathBuf>) -> Vec<PathBuf> {
  let identities = file_identities(&files);
  let mut seen = HashSet::with_capacity(files.len());
  files
    .into_iter()
    .zip(identities)
    .filter_map(|(file, identity)| identity.is_none_or(|identity| seen.insert(identity)).then_some(file))
    .collect()
}

/// What tells each file apart from the others: its device and inode numbers.
/// `None` if the file can't be read, which is reported when it is processed.
#[cfg(unix)]
fn file_identities(files: &[PathBuf]) -> Vec<Option<(u64, u64)>> {
  use std::os::unix::fs::MetadataExt as _;

  files
    .par_iter()
    .map(|file| {
      let metadata = std::fs::symlink_metadata(file).ok()?;
      Some((metadata.dev(), metadata.ino()))
    })
    .collect()
}

/// What tells each file apart from the others: its resolved path. The standard
/// library has no stable file ID on Windows, so hard links are not noticed.
#[cfg(not(unix))]
fn file_identities(files: &[PathBuf]) -> Vec<Option<PathBuf>> {
  files
    .par_iter()
    .map(|file| {
      let metadata = std::fs::symlink_metadata(file).ok()?;
      if metadata.is_symlink() {
        return None;
      }
      file.canonicalize().ok()
    })
    .collect()
}

/// Builds pattern matchers from user-provided patterns.
pub fn build_pattern_matchers(
  patterns: &[String],
  current_dir: &Path,
  workspace_root: &Path,
) -> Result<Vec<PatternMatcher>> {
  if patterns.is_empty() {
    return Ok(Vec::new());
  }

  let current_dir = align_with_workspace_root(current_dir, workspace_root);

  let mut matchers = Vec::with_capacity(patterns.len());
  for pattern in patterns {
    let raw_path = PathBuf::from(pattern);
    if raw_path.exists() {
      let abs_path = if raw_path.is_absolute() {
        align_with_workspace_root(&raw_path, workspace_root)
      } else {
        Cow::Owned(current_dir.join(&raw_path))
      };
      let normalized = normalize_relative_path(&abs_path, workspace_root);
      // Collapse any remaining .. segments so paths like src/nested/../other become
      // src/other
      let normalized = PathBuf::from(normalize_path_string(&normalized.to_string_lossy().replace('\\', "/")));
      if raw_path.is_dir() {
        if normalized.as_os_str() == "." {
          matchers.push(PatternMatcher::Any);
        } else {
          matchers.push(PatternMatcher::Dir(normalized));
        }
      } else if raw_path.is_file() {
        matchers.push(PatternMatcher::File(normalized));
      }
    } else {
      let mut glob_source = pattern.as_str().to_string();
      if raw_path.is_absolute() {
        // Align the literal directory part (before the first glob component) with
        // the workspace root's spelling, then re-append the glob part.
        let literal_prefix: PathBuf = raw_path
          .components()
          .take_while(|c| !c.as_os_str().to_string_lossy().contains(['*', '?', '[']))
          .collect();
        let aligned_prefix = align_with_workspace_root(&literal_prefix, workspace_root);
        if let (Ok(rel_prefix), Ok(glob_part)) = (
          aligned_prefix.strip_prefix(workspace_root),
          raw_path.strip_prefix(&literal_prefix),
        ) {
          glob_source = rel_prefix.join(glob_part).to_string_lossy().replace("\\", "/");
        }
      } else {
        if let Ok(workspace_relative_cwd) = current_dir.strip_prefix(workspace_root)
          && !workspace_relative_cwd.as_os_str().is_empty()
          && workspace_relative_cwd.as_os_str() != "."
        {
          let cwd_prefix = workspace_relative_cwd.to_string_lossy().replace("\\", "/");
          glob_source = normalize_path_string(&format!("{}/{}", cwd_prefix, glob_source));
        }
      }
      let glob_pattern =
        glob::Pattern::new(&glob_source).with_context(|| format!("Invalid glob pattern: {}", pattern))?;
      matchers.push(PatternMatcher::Glob(glob_pattern));
    }
  }

  Ok(matchers)
}

/// Re-expresses an absolute `path` using `workspace_root`'s spelling.
///
/// The same directory can be spelled differently: on Windows the current
/// directory may use 8.3 short names (`C:\Users\RUNNER~1`) or different case
/// from the git workdir (`C:\Users\runneradmin`), and on Unix one of them may go
/// through a symlink. Prefix checks against the workspace root then fail. When
/// `path` isn't already under `workspace_root`, canonicalize both and, if `path`
/// is inside the root, rebuild it on top of `workspace_root`. Otherwise `path`
/// is returned unchanged.
pub fn align_with_workspace_root<'a>(path: &'a Path, workspace_root: &Path) -> Cow<'a, Path> {
  if !path.is_absolute() || path.starts_with(workspace_root) {
    return Cow::Borrowed(path);
  }

  if let (Ok(canonical_path), Ok(canonical_root)) = (path.canonicalize(), workspace_root.canonicalize())
    && let Ok(rel_path) = canonical_path.strip_prefix(&canonical_root)
  {
    return Cow::Owned(workspace_root.join(rel_path));
  }

  Cow::Borrowed(path)
}

/// Converts a potentially relative path to an absolute path.
///
/// # Parameters
///
/// * `path` - The path to absolutize
///
/// # Returns
///
/// The absolute path.
pub fn absolutize_path(path: &Path) -> Result<PathBuf> {
  if path.is_absolute() {
    Ok(path.to_path_buf())
  } else {
    let current_dir = std::env::current_dir().with_context(|| "Failed to get current directory")?;
    Ok(current_dir.join(path))
  }
}

/// Checks if a path matches any of the given pattern matchers.
pub fn matches_any_pattern(path: &Path, matchers: &[PatternMatcher]) -> bool {
  if matchers.is_empty() {
    return true;
  }

  matchers.iter().any(|matcher| match matcher {
    PatternMatcher::Any => true,
    PatternMatcher::File(file_path) => path == file_path,
    PatternMatcher::Dir(dir_path) => path.starts_with(dir_path),
    PatternMatcher::Glob(pattern) => pattern.matches_path(path),
  })
}

/// Normalizes a path to be relative to a given directory.
///
/// # Parameters
///
/// * `path` - The path to normalize
/// * `current_dir` - The directory to make the path relative to
///
/// # Returns
///
/// The normalized relative path.
pub fn normalize_relative_path(path: &Path, current_dir: &Path) -> PathBuf {
  if path.is_absolute() {
    if let Ok(stripped) = path.strip_prefix(current_dir) {
      return stripped.to_path_buf();
    }

    if let Some(rel_path) = pathdiff::diff_paths(path, current_dir) {
      return rel_path;
    }
  }

  let mut normalized = PathBuf::new();
  for component in path.components() {
    if matches!(component, std::path::Component::CurDir) {
      continue;
    }
    normalized.push(component.as_os_str());
  }

  if normalized.as_os_str().is_empty() {
    PathBuf::from(".")
  } else {
    normalized
  }
}

/// Normalizes a path string by resolving `..` segments.
///
/// This is useful for glob patterns where we can't use PathBuf directly
/// since they may contain wildcards. The function resolves `..` by removing
/// the preceding path component when possible.
///
/// # Examples
/// - `subdir/../other/**/*.rs` -> `other/**/*.rs`
/// - `a/b/../../c/*.rs` -> `c/*.rs`
/// - `../other/*.rs` -> `../other/*.rs` (can't resolve, keeps as-is)
pub fn normalize_path_string(path: &str) -> String {
  let mut components: Vec<&str> = Vec::new();

  for segment in path.split('/') {
    if segment == ".." {
      // Pop the last component if it exists and isn't ".."
      if let Some(last) = components.last()
        && *last != ".."
        && !last.is_empty()
      {
        components.pop();
        continue;
      }
      components.push(segment);
    } else if segment == "." {
      // Skip current directory markers
      continue;
    } else {
      components.push(segment);
    }
  }

  components.join("/")
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_normalize_path_string_simple() {
    assert_eq!(normalize_path_string("a/b/c"), "a/b/c");
  }

  #[test]
  fn test_normalize_path_string_with_parent() {
    assert_eq!(normalize_path_string("a/b/../c"), "a/c");
  }

  #[test]
  fn test_normalize_path_string_with_current() {
    assert_eq!(normalize_path_string("a/./b/c"), "a/b/c");
  }

  #[test]
  fn test_normalize_path_string_unresolvable() {
    assert_eq!(normalize_path_string("../a/b"), "../a/b");
  }

  #[test]
  fn test_absolutize_path_already_absolute() {
    let path = std::env::temp_dir().join("absolute").join("path");
    assert!(path.is_absolute());
    let result = absolutize_path(&path).unwrap();
    assert_eq!(result, path);
  }

  #[cfg(unix)]
  #[test]
  fn test_align_with_workspace_root_rewrites_symlinked_spelling() {
    let temp = tempfile::tempdir().unwrap();
    let real_root = temp.path().join("real");
    std::fs::create_dir_all(real_root.join("src")).unwrap();
    let link_root = temp.path().join("link");
    std::os::unix::fs::symlink(&real_root, &link_root).unwrap();

    let via_link = link_root.join("src");
    assert_eq!(align_with_workspace_root(&via_link, &real_root), real_root.join("src"));

    // Already under the root, or outside it: unchanged
    let inside = real_root.join("src");
    assert_eq!(align_with_workspace_root(&inside, &real_root), inside);
    assert_eq!(align_with_workspace_root(temp.path(), &real_root), temp.path());
  }

  #[test]
  fn test_matches_any_pattern_empty() {
    let matchers: Vec<PatternMatcher> = vec![];
    assert!(matches_any_pattern(Path::new("any/path"), &matchers));
  }

  #[test]
  fn test_matches_any_pattern_any() {
    let matchers = vec![PatternMatcher::Any];
    assert!(matches_any_pattern(Path::new("any/path"), &matchers));
  }

  #[test]
  fn test_matches_any_pattern_file() {
    let matchers = vec![PatternMatcher::File(PathBuf::from("src/main.rs"))];
    assert!(matches_any_pattern(Path::new("src/main.rs"), &matchers));
    assert!(!matches_any_pattern(Path::new("src/lib.rs"), &matchers));
  }

  #[test]
  fn test_matches_any_pattern_dir() {
    let matchers = vec![PatternMatcher::Dir(PathBuf::from("src"))];
    assert!(matches_any_pattern(Path::new("src/main.rs"), &matchers));
    assert!(matches_any_pattern(Path::new("src/lib.rs"), &matchers));
    assert!(!matches_any_pattern(Path::new("tests/test.rs"), &matchers));
  }
}
