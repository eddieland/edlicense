//! # Content Module
//!
//! Checks and fixes one file that is in memory, without touching the disk.

use std::path::Path;

use anyhow::{Result, anyhow};

use super::file_io::LICENSE_READ_LIMIT;
use super::{FileIO, Processor, align_with_workspace_root};
use crate::file_filter::FileFilter;

/// What [`Processor::process_content`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentStatus {
  /// The file is not checked, for this reason.
  Ignored(String),
  /// The file has a license header, and its year is current.
  Ok,
  /// The file has no license header. Holds the whole file with one.
  Missing(String),
  /// The copyright year is out of date. Holds the whole file with the current
  /// one.
  Outdated(String),
}

impl Processor {
  /// Checks `content` as if it were the file at `path`.
  ///
  /// The path selects the comment style and the ignore rules. It has to be
  /// absolute, but does not have to exist, and is not read or written.
  ///
  /// # Errors
  ///
  /// Returns an error if a `.licenseignore` file cannot be read, or, unless the
  /// processor only checks, if the header would not be recognized once added.
  pub fn process_content(&self, path: &Path, content: &str) -> Result<ContentStatus> {
    if let Some(reason) = self.content_ignored_reason(path)? {
      return Ok(ContentStatus::Ignored(reason));
    }

    let prefix = FileIO::license_check_prefix(content);
    if self.has_license(prefix) {
      if self.preserve_years {
        return Ok(ContentStatus::Ok);
      }
      // A check of a file on disk reads only this prefix, so an old year further
      // down must not fail a check here either.
      if self.check_only && self.content_transformer.update_year_in_license(prefix)? == prefix {
        return Ok(ContentStatus::Ok);
      }
      let updated = self.content_transformer.update_year_in_license(content)?;
      return Ok(if updated == content {
        ContentStatus::Ok
      } else {
        ContentStatus::Outdated(updated.into_owned())
      });
    }

    let header = self
      .render_formatted_license(path)?
      .ok_or_else(|| anyhow!("No comment style defined for {}", path.display()))?;
    let fixed = self.content_transformer.insert_license(content, &header);
    if !self.check_only {
      self.ensure_recognized(&fixed)?;
    }
    Ok(ContentStatus::Missing(fixed))
  }

  /// Fails if the next run would not recognize the header in `fixed`, because then
  /// every run would add another one.
  pub(super) fn ensure_recognized(&self, fixed: &str) -> Result<()> {
    if self.has_license(FileIO::license_check_prefix(fixed)) {
      return Ok(());
    }
    Err(anyhow!(
      "Not adding the license header, because the next run would not recognize it and would add another one. \
         Without --strict, the license needs the word \"copyright\" near its start; \
         with --strict, the whole license must fit in the first {} KB of the file",
      LICENSE_READ_LIMIT / 1024
    ))
  }

  /// Shows or saves the diff between `content` and `fixed`, if the user asked for
  /// diffs.
  pub fn show_requested_diff(&self, path: &Path, content: &str, fixed: &str) {
    if (self.diff_manager.show_diff || self.diff_manager.save_diff_path.is_some())
      && let Err(e) = self.diff_manager.display_diff(path, content, fixed)
    {
      tracing::warn!("Failed to display diff for {}: {}", path.display(), e);
    }
  }

  fn content_ignored_reason(&self, path: &Path) -> Result<Option<String>> {
    // Ignore patterns only match below the workspace root, so spell the path the
    // same way as the root. Only the part that exists can be compared with it.
    let existing = path.ancestors().skip(1).find(|dir| dir.is_dir());
    let aligned = match existing.and_then(|dir| Some((dir, path.strip_prefix(dir).ok()?))) {
      Some((dir, rest)) => align_with_workspace_root(dir, &self.workspace_root).join(rest),
      None => path.to_path_buf(),
    };

    let filters: [Option<&dyn FileFilter>; 2] = [
      Some(&self.file_filter),
      self.extension_filter.as_ref().map(|filter| filter as &dyn FileFilter),
    ];
    for filter in filters.into_iter().flatten() {
      let result = filter.should_process(&aligned)?;
      if !result.should_process {
        return Ok(Some(result.reason.unwrap_or_else(|| "Unknown reason".to_string())));
      }
    }

    if !self.template_manager.can_handle_file_type(&aligned) {
      return Ok(Some("No comment style defined for extension".to_string()));
    }

    if let Some(parent) = aligned.parent()
      && self.get_or_create_ignore_manager(parent)?.is_ignored(&aligned)
    {
      return Ok(Some("Matches .licenseignore pattern".to_string()));
    }
    Ok(None)
  }
}
