//! # Check Command
//!
//! This module implements the check/modify command for license headers.
//! This is the default command when no subcommand is specified.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process;
use std::time::Instant;

use anyhow::{Context, Result};
use chrono::Datelike;
use clap::{Args, ValueEnum};
use tracing::debug;

use crate::config::{CliOverrides, Config, DEFAULT_CONFIG_FILENAME, load_config};
use crate::diff::DiffManager;
use crate::file_filter::ExtensionFilter;
use crate::info_log;
use crate::json_output::JsonOutput;
use crate::license_detection::ContentBasedLicenseDetector;
use crate::logging::{ColorMode, init_tracing, set_quiet, set_verbose};
use crate::output::{
  CategorizedReports, print_added_files, print_all_files_ok, print_blank_line, print_hint, print_missing_files,
  print_no_files, print_outdated_files, print_start_message, print_summary, print_updated_files,
};
use crate::processor::{ContentStatus, Processor, ProcessorConfig};
use crate::report::{FileReport, ProcessingSummary, ReportFormat, ReportGenerator};
use crate::templates::{LicenseData, TemplateManager, create_resolver};
use crate::tree::print_tree;
use crate::workspace::{absolutize_file, resolve_workspace, resolve_workspace_for_file};

/// What to print to stdout
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
  /// Text for people; may change between releases
  #[default]
  Text,
  /// One JSON document for programs, described by docs/output-v1.schema.json
  Json,
}

/// Arguments for the check command
#[derive(Args, Debug, Default)]
pub struct CheckArgs {
  /// File or directory patterns to process. Directories are processed
  /// recursively [default: the current directory]
  #[arg(required = false)]
  pub patterns: Vec<String>,

  /// Plan tree mode: show a tree of files that would be checked without
  /// inspecting file contents
  #[arg(long, short = 't')]
  pub plan_tree: bool,

  /// Path to config file (default: .edlicense.toml in workspace root)
  #[arg(long, value_name = "FILE")]
  pub config: Option<PathBuf>,

  /// Ignore config file even if present
  #[arg(long)]
  pub no_config: bool,

  /// Dry run mode: only check for license headers without modifying files
  /// (default)
  #[arg(long, group = "mode", hide = true)]
  pub dry_run: bool,

  /// Modify mode: add or update license headers in files
  #[arg(
    long,
    group = "mode",
    help = "Modify mode: add or update license headers in files

[default: --dry-run]"
  )]
  pub modify: bool,

  /// Show diff of changes in dry run mode
  #[arg(long)]
  pub show_diff: bool,

  /// Save diff of changes to a file in dry run mode
  #[arg(long, short = 'o', value_name = "FILE")]
  pub save_diff: Option<PathBuf>,

  /// License file to use (default: `license-file` in the config file)
  #[arg(long, short = 'f', required = false, value_name = "FILE")]
  pub license_file: Option<PathBuf>,

  /// File patterns to ignore (supports glob patterns)
  #[arg(long, short = 'i')]
  pub ignore: Vec<String>,

  /// Only process files with these extensions (repeatable, case-insensitive)
  #[arg(long, value_name = "EXT")]
  pub include_ext: Vec<String>,

  /// Exclude files with these extensions (repeatable, case-insensitive)
  #[arg(long, value_name = "EXT")]
  pub exclude_ext: Vec<String>,

  /// Override comment style for an extension (repeatable, format: EXT:STYLE)
  /// Example: --comment-style "java:// " --comment-style "xyz:# "
  #[arg(long, value_name = "EXT:STYLE")]
  pub comment_style: Vec<String>,

  /// Copyright year(s)
  #[arg(long)]
  pub year: Option<String>,

  /// Increase verbosity (-v info, -vv debug, -vvv trace)
  #[arg(short, long, action = clap::ArgAction::Count)]
  pub verbose: u8,

  /// Suppress all output except errors
  #[arg(short, long, conflicts_with = "verbose")]
  pub quiet: bool,

  /// Preserve existing years in license headers
  #[arg(long)]
  pub preserve_years: bool,

  /// Ratchet mode: only check and format files that have changed relative to a
  /// git reference
  #[arg(long, value_name = "REF")]
  pub ratchet: Option<String>,

  /// Only include committed changes in ratchet mode (exclude staged and unstaged files).
  /// Useful in CI where only committed changes should be checked.
  #[arg(long, requires = "ratchet")]
  pub ratchet_committed_only: bool,

  /// Path to a global license ignore file (overrides GLOBAL_LICENSE_IGNORE
  /// environment variable)
  #[arg(long, value_name = "FILE")]
  pub global_ignore_file: Option<PathBuf>,

  /// Only consider files in the current git repository (default when in a git
  /// repository)
  #[arg(long, default_missing_value = "true", num_args = 0..=1)]
  pub git_only: Option<bool>,

  /// Use strict content-based license detection (more accurate, slower)
  #[arg(long)]
  pub strict: bool,

  /// Control when to use colored output (auto, never, always)
  #[arg(
    long,
    value_name = "WHEN",
    num_args = 0..=1,
    default_value_t = ColorMode::Auto,
    default_missing_value = "always",
    value_enum
  )]
  pub colors: ColorMode,

  /// What to print to stdout. With `json`, the exit code is 0 if all is well, 1
  /// if a file needs a header or a new year, and 2 on any error
  #[arg(
    long,
    value_name = "FORMAT",
    default_value = "text",
    value_enum,
    conflicts_with = "plan_tree"
  )]
  pub output_format: OutputFormat,

  /// Read one file from stdin, as if it were at this path, and never touch the
  /// path itself. With --modify, print the file with its header to stdout
  #[arg(
    long,
    visible_alias = "stdin-filename",
    value_name = "PATH",
    conflicts_with_all = ["patterns", "plan_tree", "ratchet", "git_only", "report_html", "report_json", "report_csv"]
  )]
  pub stdin_filepath: Option<PathBuf>,

  /// Generate an HTML report of license status and save to the specified path
  #[arg(long, value_name = "OUTPUT")]
  pub report_html: Option<PathBuf>,

  /// Generate a JSON report of license status and save to the specified path
  #[arg(long, value_name = "OUTPUT")]
  pub report_json: Option<PathBuf>,

  /// Generate a CSV report of license status and save to the specified path
  #[arg(long, value_name = "OUTPUT")]
  pub report_csv: Option<PathBuf>,

  /// Skip git repository ownership check. Useful when running in Docker or
  /// other containerized environments where the repository may be owned by a
  /// different user.
  #[arg(long)]
  pub skip_git_owner_check: bool,
}

impl CheckArgs {
  /// The exit code for an error, as opposed to a file that needs a header.
  ///
  /// Text output keeps using 1 for both, as it always has.
  pub const fn error_exit_code(&self) -> i32 {
    match (self.output_format, &self.stdin_filepath) {
      (OutputFormat::Text, None) => 1,
      _ => 2,
    }
  }

  /// Validate the arguments and return an error if invalid
  fn validate(&self) -> Result<(), String> {
    if self.stdin_filepath.is_some() && self.modify && self.output_format == OutputFormat::Json {
      return Err(
        "--stdin-filepath with --modify prints the file to stdout, so it can't be used with --output-format json"
          .to_string(),
      );
    }

    // A mistyped path would otherwise select no files, and pass. A glob that
    // matches nothing is allowed.
    let missing: Vec<&str> = self
      .patterns
      .iter()
      .map(String::as_str)
      .filter(|pattern| !pattern.contains(['*', '?', '[']) && std::fs::symlink_metadata(pattern).is_err())
      .collect();
    if !missing.is_empty() {
      return Err(format!("No such file or directory: {}", missing.join(", ")));
    }
    Ok(())
  }
}

/// Run the check command with the given arguments
pub fn run_check(mut args: CheckArgs) -> Result<()> {
  if args.patterns.is_empty() && args.stdin_filepath.is_none() {
    args.patterns.push(".".to_string());
  }

  let json = args.output_format == OutputFormat::Json;
  let error_exit_code = args.error_exit_code();

  // Validate arguments
  if let Err(e) = args.validate() {
    eprintln!("ERROR: {e}");
    process::exit(error_exit_code);
  }

  // Initialize tracing subscriber for structured logging
  init_tracing(args.quiet, args.verbose);

  // Set verbose mode for output formatting and info_log! macro
  if json || (args.stdin_filepath.is_some() && args.modify) {
    // Nothing but the document or the file may reach stdout. Logs still go to
    // stderr.
    set_quiet();
  } else if args.verbose > 0 {
    set_verbose();
  } else if args.quiet {
    set_quiet();
  }
  args.colors.apply();

  // Handle plan-tree mode early - doesn't need license file
  if args.plan_tree {
    return run_plan_tree(&args);
  }

  // Disable git ownership check if requested (useful in Docker)
  if args.skip_git_owner_check {
    debug!("Disabling git repository ownership check");
    // SAFETY: This is safe to call as long as no git operations are in progress.
    // We call this early, before any Repository operations.
    unsafe {
      let _ = git2::opts::set_verify_owner_validation(false);
    }
  }

  // Set global ignore file if provided
  if let Some(ref global_ignore_file) = args.global_ignore_file {
    if let Some(path_str) = global_ignore_file.to_str() {
      // SAFETY:
      // This is safe because we control the lifetime of the program
      unsafe {
        std::env::set_var("GLOBAL_LICENSE_IGNORE", path_str);
      }
      debug!("Setting GLOBAL_LICENSE_IGNORE to {}", global_ignore_file.display());
    } else {
      eprintln!("Warning: Could not convert global ignore file path to string");
    }
  }

  let year = args.year.unwrap_or_else(|| chrono::Local::now().year().to_string());

  let license_data = LicenseData { year };

  // Determine mode (dry run is default if neither is specified or if dry_run is
  // explicitly set)
  let check_only = args.dry_run || !args.modify;

  let diff_manager = DiffManager::new(args.show_diff, args.save_diff);
  diff_manager.init()?;

  let workspace = match &args.stdin_filepath {
    Some(path) => resolve_workspace_for_file(path)?,
    None => resolve_workspace(&args.patterns)?,
  };
  let workspace_root = workspace.root().to_path_buf();

  // The one file on stdin was asked for by name, and may be new
  let git_only = args.stdin_filepath.is_none() && args.git_only.unwrap_or_else(|| workspace.is_git());
  if git_only {
    if workspace.is_git() {
      info_log!("Git repository detected, only processing tracked files");
      debug!("Using workspace root: {}", workspace_root.display());
    } else {
      eprintln!("ERROR: Git-only mode is enabled, but not in a git repository");
      eprintln!("When --git-only is enabled, you must run edlicense from inside a git repository");
      process::exit(error_exit_code);
    }
  }

  // Load configuration file if present
  let mut config = load_config(args.config.as_deref(), &workspace_root, args.no_config)?;

  if config.is_some() {
    debug!("Using configuration file");
  }

  // The CLI flag takes precedence over the config file
  let Some(license_file) = args
    .license_file
    .or_else(|| config.as_ref().and_then(|c| c.license_file.clone()))
  else {
    eprintln!("ERROR: No license file. Pass --license-file <FILE>, or set `license-file` in {DEFAULT_CONFIG_FILENAME}");
    process::exit(error_exit_code);
  };

  // Parse and apply CLI comment style overrides
  let cli_overrides = if !args.comment_style.is_empty() {
    match CliOverrides::from_cli_args(&args.comment_style) {
      Ok(overrides) => Some(overrides),
      Err(e) => {
        eprintln!("ERROR: {}", e);
        process::exit(error_exit_code);
      }
    }
  } else {
    None
  };

  // Merge CLI overrides into config (creating default config if none exists)
  if let Some(overrides) = cli_overrides {
    let cfg = config.get_or_insert_with(Config::default);
    cfg.merge_cli_overrides(overrides);
  }

  // Create the extension filter from config and CLI args
  let extension_filter = {
    let mut filter = config
      .as_ref()
      .map(|c| ExtensionFilter::new(&c.extensions))
      .unwrap_or_else(|| ExtensionFilter::from_cli(Vec::new(), Vec::new()));

    // Merge CLI args (CLI takes precedence over config)
    filter.merge_cli(args.include_ext, args.exclude_ext);

    if filter.is_active() {
      debug!("Extension filtering is active");
      Some(filter)
    } else {
      None
    }
  };

  // Determine if strict mode is enabled (CLI flag takes precedence over config)
  let use_strict_detection = args.strict || config.as_ref().is_some_and(|c| c.detection.strict);

  // Strict detection has to see past comment prefixes that contain words
  let comment_prefixes: Vec<String> = config
    .iter()
    .flat_map(|c| c.comment_styles.values().chain(c.filenames.values()))
    .map(|style| style.middle.clone())
    .collect();

  // Create the comment style resolver
  let resolver = create_resolver(config);

  // Create template manager with the resolver
  let mut template_manager = TemplateManager::with_resolver(resolver);
  template_manager
    .load_template(&license_file)
    .with_context(|| format!("Failed to load license template from {}", license_file.display()))?;

  // Create license detector based on strict mode
  let license_detector: Option<Box<dyn crate::license_detection::LicenseDetector + Send + Sync>> =
    if use_strict_detection {
      debug!("Using strict content-based license detection");
      // Render the template to get the license text for content-based detection
      let license_text = template_manager
        .render(&license_data)
        .with_context(|| "Failed to render license template for strict detection")?;
      let detector = ContentBasedLicenseDetector::new(&license_text, None)
        .with_comment_prefixes(comment_prefixes.iter().map(String::as_str));
      Some(Box::new(detector))
    } else {
      None // Use default SimpleLicenseDetector
    };

  let processor = Processor::new(ProcessorConfig {
    workspace_is_git: workspace.is_git(),
    check_only,
    preserve_years: args.preserve_years,
    git_only,
    ratchet_reference: args.ratchet,
    ratchet_committed_only: args.ratchet_committed_only,
    ignore_patterns: args.ignore,
    diff_manager: Some(diff_manager),
    extension_filter,
    license_detector,
    ..ProcessorConfig::new(template_manager, license_data, workspace_root.clone())
  })?;

  if let Some(path) = &args.stdin_filepath {
    return run_stdin(&processor, path, &workspace_root, check_only, json);
  }

  // Collect files to get count for start message.
  // When using git-list mode, collect once and reuse for processing to avoid
  // duplicate git operations.
  let collected_files: Option<Vec<std::path::PathBuf>> = if processor.should_use_git_list() {
    Some(processor.collect_files(&args.patterns)?)
  } else {
    None
  };

  // The count is only for the text output, and can take a second walk of the tree
  if !json {
    let file_count = if let Some(ref files) = collected_files {
      files.len()
    } else {
      processor.collect_planned_files(&args.patterns)?.len()
    };

    // Print start message with file count
    print_start_message(file_count, !check_only);

    // Short-circuit if no files to process
    if file_count == 0 {
      print_blank_line();
      print_no_files();
      return Ok(());
    }
  }

  // Start timing
  let start_time = Instant::now();

  let has_missing_license = if let Some(files) = collected_files {
    processor.process_collected(files)?
  } else {
    processor.process(&args.patterns)?
  };

  // Calculate elapsed time
  let elapsed = start_time.elapsed();

  // Get file reports from processor for report generation (take ownership to
  // avoid clone)
  let file_reports = std::mem::take(&mut *processor.file_reports.lock().expect("mutex poisoned"));

  // Create report summary
  let summary = ProcessingSummary::from_reports(&file_reports, elapsed);

  if json {
    let errors = std::mem::take(&mut *processor.file_errors.lock().expect("mutex poisoned"));
    let output = JsonOutput::new(&file_reports, &errors, &workspace_root, check_only);
    if !write_reports(
      &args.report_html,
      &args.report_json,
      &args.report_csv,
      &file_reports,
      &summary,
    ) {
      eprintln!("ERROR: Failed to write a report");
      process::exit(error_exit_code);
    }
    output.print()?;
    process::exit(output.exit_code());
  }

  // Categorize reports for output
  let categorized = CategorizedReports::from_reports(&file_reports);

  // Print the output based on mode
  // Note: has_missing_license is the authoritative flag - it's set when files
  // fail to process (unreadable, etc.) even if they don't appear in file_reports
  print_blank_line();

  if check_only {
    // Check mode: show missing and outdated files
    let has_missing = !categorized.missing.is_empty();
    let has_outdated = !categorized.updated.is_empty();

    if !has_missing_license && !has_outdated {
      print_all_files_ok();
    } else {
      // Split the limit between lists if both have content
      let limit = if has_missing && has_outdated { Some(10) } else { None };

      if has_missing {
        print_missing_files(&categorized.missing, Some(&workspace_root), limit);
      }
      if has_outdated {
        if has_missing {
          print_blank_line();
        }
        print_outdated_files(&categorized.updated, Some(&workspace_root), limit);
      }
    }
    // If has_missing_license but categorized.missing is empty, files failed to
    // process - errors were already logged, so we skip the success message
  } else {
    // Modify mode: show what was changed
    if !categorized.added.is_empty() {
      print_added_files(&categorized.added, Some(&workspace_root));
    }
    if !categorized.updated.is_empty() {
      if !categorized.added.is_empty() {
        print_blank_line();
      }
      print_updated_files(&categorized.updated, Some(&workspace_root));
    }
    // Only show success if nothing was changed AND no failures occurred
    if categorized.added.is_empty() && categorized.updated.is_empty() && !has_missing_license {
      print_all_files_ok();
    }
  }

  // Print summary
  print_blank_line();
  print_summary(&summary, check_only);

  // Print hint if there are issues in check mode
  let has_outdated = !categorized.updated.is_empty();
  if check_only && (has_missing_license || has_outdated) {
    print_blank_line();
    let hint = match (has_missing_license, has_outdated) {
      (true, true) => "Run with --modify to add missing headers and update years.",
      (true, false) => "Run with --modify to add missing headers.",
      (false, true) => "Run with --modify to update outdated years.",
      (false, false) => unreachable!(),
    };
    print_hint(hint);
  }

  write_reports(
    &args.report_html,
    &args.report_json,
    &args.report_csv,
    &file_reports,
    &summary,
  );

  // Exit with non-zero code if in check mode and there are issues
  if check_only && (has_missing_license || has_outdated) {
    process::exit(1);
  }

  Ok(())
}

/// Check or fix the one file that is on stdin.
///
/// Editors and formatters replace their buffer with what this prints in modify
/// mode, so it prints the whole file whenever it exits with 0, also when there
/// is nothing to change or the file is ignored.
fn run_stdin(processor: &Processor, path: &Path, workspace_root: &Path, check_only: bool, json: bool) -> Result<()> {
  let mut content = String::new();
  std::io::stdin()
    .read_to_string(&mut content)
    .with_context(|| format!("Failed to read {} from stdin", path.display()))?;

  let path = absolutize_file(path)?;
  let status = processor.process_content(&path, &content)?;

  if check_only && let ContentStatus::Missing(fixed) | ContentStatus::Outdated(fixed) = &status {
    processor.show_requested_diff(&path, &content, fixed);
  }

  if !check_only {
    let output = match &status {
      ContentStatus::Missing(fixed) | ContentStatus::Outdated(fixed) => fixed,
      ContentStatus::Ok | ContentStatus::Ignored(_) => &content,
    };
    let mut stdout = std::io::stdout().lock();
    return stdout
      .write_all(output.as_bytes())
      .and_then(|()| stdout.flush())
      .context("Failed to write the file to stdout");
  }

  let (report, needs_change) = match status {
    ContentStatus::Ignored(reason) => (FileReport::skipped(path, reason), false),
    ContentStatus::Ok => (FileReport::ok(path), false),
    ContentStatus::Missing(_) => (FileReport::missing(path), true),
    ContentStatus::Outdated(_) => (FileReport::year_updated(path), true),
  };
  if json {
    JsonOutput::new(std::slice::from_ref(&report), &[], workspace_root, check_only).print()?;
  } else if report.has_license {
    if needs_change {
      print_outdated_files(&[&report], Some(workspace_root), None);
    }
  } else if needs_change {
    print_missing_files(&[&report], Some(workspace_root), None);
  }
  if needs_change {
    process::exit(1);
  }
  Ok(())
}

/// Write the reports that were asked for to their files. Returns whether all of
/// them were written.
fn write_reports(
  html: &Option<PathBuf>,
  json: &Option<PathBuf>,
  csv: &Option<PathBuf>,
  file_reports: &[FileReport],
  summary: &ProcessingSummary,
) -> bool {
  let mut all_written = true;
  for (path, format) in [
    (html, ReportFormat::Html),
    (json, ReportFormat::Json),
    (csv, ReportFormat::Csv),
  ] {
    let Some(path) = path else { continue };
    if let Err(e) = ReportGenerator::new(format, path).generate(file_reports, summary) {
      tracing::warn!("Error generating {} report: {}", format, e);
      all_written = false;
    } else {
      info_log!("Generated {} report at {}", format, path.display());
    }
  }
  all_written
}

/// Run in plan-tree mode: show a tree of files that would be checked.
fn run_plan_tree(args: &CheckArgs) -> Result<()> {
  // Disable git ownership check if requested (useful in Docker)
  if args.skip_git_owner_check {
    debug!("Disabling git repository ownership check");
    // SAFETY: This is safe to call as long as no git operations are in progress.
    // We call this early, before any Repository operations.
    unsafe {
      let _ = git2::opts::set_verify_owner_validation(false);
    }
  }

  // Set global ignore file if provided
  if let Some(ref global_ignore_file) = args.global_ignore_file {
    if let Some(path_str) = global_ignore_file.to_str() {
      // SAFETY:
      // This is safe because we control the lifetime of the program
      unsafe {
        std::env::set_var("GLOBAL_LICENSE_IGNORE", path_str);
      }
      debug!("Setting GLOBAL_LICENSE_IGNORE to {}", global_ignore_file.display());
    } else {
      eprintln!("Warning: Could not convert global ignore file path to string");
    }
  }

  let workspace = resolve_workspace(&args.patterns)?;
  let workspace_root = workspace.root().to_path_buf();

  let git_only = args.git_only.unwrap_or_else(|| workspace.is_git());
  if git_only && !workspace.is_git() {
    eprintln!("ERROR: Git-only mode is enabled, but not in a git repository");
    eprintln!("When --git-only is enabled, you must run edlicense from inside a git repository");
    process::exit(1);
  }

  // Load configuration file if present (needed for extension filtering)
  let config = load_config(args.config.as_deref(), &workspace_root, args.no_config)?;

  // Create the extension filter from config and CLI args
  let extension_filter = {
    let mut filter = config
      .as_ref()
      .map(|c| ExtensionFilter::new(&c.extensions))
      .unwrap_or_else(|| ExtensionFilter::from_cli(Vec::new(), Vec::new()));

    // Merge CLI args (CLI takes precedence over config)
    filter.merge_cli(args.include_ext.clone(), args.exclude_ext.clone());

    if filter.is_active() {
      debug!("Extension filtering is active");
      Some(filter)
    } else {
      None
    }
  };

  // Create a minimal processor for file collection
  // We need a dummy template manager since we won't actually process files
  let template_manager = TemplateManager::new();
  let license_data = LicenseData {
    year: String::new(), // Not used in plan-tree mode
  };

  let processor = Processor::new(ProcessorConfig {
    workspace_is_git: workspace.is_git(),
    check_only: true,
    git_only,
    ratchet_reference: args.ratchet.clone(),
    ratchet_committed_only: args.ratchet_committed_only,
    ignore_patterns: args.ignore.clone(),
    extension_filter,
    ..ProcessorConfig::new(template_manager, license_data, workspace_root.clone())
  })?;

  // Collect files that would be processed
  let files = processor.collect_planned_files(&args.patterns)?;

  // Print the tree
  let tree_output = print_tree(&files, Some(&workspace_root));
  println!("{}", tree_output);

  Ok(())
}
