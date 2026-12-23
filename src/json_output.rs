//! # JSON Output Module
//!
//! The document that `--output-format json` prints to stdout. This is a public
//! interface: `docs/output-v1.schema.json` describes it, and `examples/json_output.md`
//! says what may change without a new [`SCHEMA_VERSION`].

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Serialize;

use crate::processor::align_with_workspace_root;
use crate::report::{FileAction, FileReport};

/// Version of the document's shape. Raise it when a field is removed or renamed,
/// or changes its meaning. Adding a field does not need a new version.
pub const SCHEMA_VERSION: u32 = 1;

/// The whole document.
#[derive(Debug, Serialize)]
pub struct JsonOutput {
  schema_version: u32,
  edlicense_version: &'static str,
  mode: Mode,
  root: String,
  files: Vec<JsonFile>,
  summary: JsonSummary,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
  Check,
  Modify,
}

/// A file that needs attention, was changed, or could not be processed.
#[derive(Debug, Serialize)]
struct JsonFile {
  path: String,
  status: Status,
  #[serde(skip_serializing_if = "Option::is_none")]
  message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
  Missing,
  Outdated,
  Added,
  Updated,
  Error,
}

#[derive(Debug, Default, Serialize)]
struct JsonSummary {
  ok: usize,
  missing: usize,
  outdated: usize,
  added: usize,
  updated: usize,
  ignored: usize,
  errors: usize,
}

impl JsonOutput {
  /// Builds the document from the results of a run.
  pub fn new(reports: &[FileReport], errors: &[(PathBuf, String)], root: &Path, check_only: bool) -> Self {
    let mut summary = JsonSummary::default();
    let mut files = Vec::new();

    for report in reports {
      let status = if report.ignored {
        summary.ignored += 1;
        continue;
      } else {
        match (&report.action_taken, check_only) {
          (Some(FileAction::Added), _) => Status::Added,
          (Some(FileAction::YearUpdated), true) => Status::Outdated,
          (Some(FileAction::YearUpdated), false) => Status::Updated,
          _ if report.has_license => {
            summary.ok += 1;
            continue;
          }
          _ => Status::Missing,
        }
      };
      match status {
        Status::Missing => summary.missing += 1,
        Status::Outdated => summary.outdated += 1,
        Status::Added => summary.added += 1,
        Status::Updated => summary.updated += 1,
        Status::Error => summary.errors += 1,
      }
      files.push(JsonFile {
        path: relative_path(&report.path, root),
        status,
        message: None,
      });
    }

    summary.errors += errors.len();
    files.extend(errors.iter().map(|(path, message)| JsonFile {
      path: relative_path(path, root),
      status: Status::Error,
      message: Some(message.clone()),
    }));

    // Files are processed in parallel, so sort them to keep the output stable
    files.sort_by(|a, b| (&a.path, a.status).cmp(&(&b.path, b.status)));

    Self {
      schema_version: SCHEMA_VERSION,
      edlicense_version: env!("CARGO_PKG_VERSION"),
      mode: if check_only { Mode::Check } else { Mode::Modify },
      // git gives the root with a trailing slash; collecting the components drops it
      root: forward_slashes(&root.components().collect::<PathBuf>()),
      files,
      summary,
    }
  }

  /// The exit code that goes with this document: 0 if there is nothing left to
  /// do, 1 if a file needs a header or a new year, 2 if a file could not be
  /// processed.
  pub const fn exit_code(&self) -> i32 {
    if self.summary.errors > 0 {
      2
    } else if self.summary.missing > 0 || self.summary.outdated > 0 {
      1
    } else {
      0
    }
  }

  /// Prints the document to stdout.
  pub fn print(&self) -> Result<()> {
    let mut text = serde_json::to_string_pretty(self).context("Failed to serialize the JSON output")?;
    text.push('\n');
    let mut stdout = std::io::stdout().lock();
    stdout
      .write_all(text.as_bytes())
      .and_then(|()| stdout.flush())
      .context("Failed to write the JSON output")
  }
}

/// The path relative to `root`, or the absolute path if the file is outside it.
fn relative_path(path: &Path, root: &Path) -> String {
  let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
  let absolute = align_with_workspace_root(&absolute, root);
  forward_slashes(absolute.strip_prefix(root).unwrap_or(&absolute))
}

fn forward_slashes(path: &Path) -> String {
  let path = path.to_string_lossy();
  if cfg!(windows) {
    path.replace('\\', "/")
  } else {
    path.into_owned()
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn keys(value: &serde_json::Value) -> Vec<&str> {
    let mut keys: Vec<_> = value
      .as_object()
      .expect("an object")
      .keys()
      .map(String::as_str)
      .collect();
    keys.sort_unstable();
    keys
  }

  /// The schema is the promise to consumers, so it must name exactly what we print.
  #[test]
  fn test_schema_matches_output() {
    let schema: serde_json::Value =
      serde_json::from_str(include_str!("../docs/output-v1.schema.json")).expect("valid JSON");
    let root = std::env::temp_dir();
    let errors = [(root.join("bad.rs"), "no".to_string())];
    let output = serde_json::to_value(JsonOutput::new(&[], &errors, &root, true)).expect("serializable");

    assert_eq!(schema["properties"]["schema_version"]["const"], SCHEMA_VERSION);
    assert_eq!(keys(&schema["properties"]), keys(&output));
    assert_eq!(
      keys(&schema["properties"]["summary"]["properties"]),
      keys(&output["summary"])
    );
    let file = &schema["properties"]["files"]["items"]["properties"];
    assert_eq!(keys(file), keys(&output["files"][0]));

    let statuses = [
      Status::Missing,
      Status::Outdated,
      Status::Added,
      Status::Updated,
      Status::Error,
    ];
    let statuses = serde_json::to_value(statuses).expect("serializable");
    assert_eq!(file["status"]["enum"], statuses);
  }

  #[test]
  fn test_errors_outrank_findings_in_exit_code() {
    let root = std::env::temp_dir();
    let missing = [FileReport::missing(root.join("a.rs"))];
    let outdated = [FileReport::year_updated(root.join("a.rs"))];
    let errors = [(root.join("bad.rs"), "no".to_string())];

    assert_eq!(JsonOutput::new(&[], &[], &root, true).exit_code(), 0);
    assert_eq!(JsonOutput::new(&missing, &[], &root, true).exit_code(), 1);
    assert_eq!(JsonOutput::new(&outdated, &[], &root, true).exit_code(), 1);
    assert_eq!(JsonOutput::new(&outdated, &[], &root, false).exit_code(), 0);
    assert_eq!(JsonOutput::new(&missing, &errors, &root, true).exit_code(), 2);
  }
}
