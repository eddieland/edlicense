//! # Configuration Module
//!
//! This module provides configuration support for edlicense, allowing users to
//! customize comment styles for file extensions and control extension
//! filtering.
//!
//! Configuration can be specified in a `.edlicense.toml` file or via the
//! `EDLICENSE_CONFIG` environment variable.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use tracing::{debug, info};

use crate::templates::get_builtin_style_for_extension;

/// The default config file name.
pub const DEFAULT_CONFIG_FILENAME: &str = ".edlicense.toml";

/// Environment variable for specifying config file path.
pub const CONFIG_ENV_VAR: &str = "EDLICENSE_CONFIG";

/// User-defined comment style configuration.
///
/// This struct represents a custom comment style that can be specified in the
/// configuration file. It defines how license comments should be formatted for
/// a specific file extension.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct CommentStyleConfig {
  /// The string to use at the top of a comment block (e.g., "/*").
  /// Optional for line-style comments.
  #[serde(default)]
  pub top: String,

  /// The string to use at the beginning of each line in the comment block
  /// (e.g., " * " or "// ").
  pub middle: String,

  /// The string to use at the bottom of a comment block (e.g., " */").
  /// Optional for line-style comments.
  #[serde(default)]
  pub bottom: String,
}

impl CommentStyleConfig {
  /// Create a new line-comment style (no top/bottom markers).
  pub fn line(prefix: &str) -> Self {
    Self {
      top: String::new(),
      middle: prefix.to_string(),
      bottom: String::new(),
    }
  }

  /// Create a new block-comment style.
  #[cfg(test)]
  pub fn block(top: &str, middle: &str, bottom: &str) -> Self {
    Self {
      top: top.to_string(),
      middle: middle.to_string(),
      bottom: bottom.to_string(),
    }
  }
}

/// Configuration for extension-based file filtering.
///
/// This allows users to include or exclude specific file extensions from
/// processing. If `include` is specified, only files with those extensions
/// will be processed. If only `exclude` is specified, all files except those
/// with the excluded extensions will be processed.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
pub struct ExtensionConfig {
  /// If specified, only process files with these extensions.
  /// All other extensions will be excluded.
  #[serde(default)]
  pub include: Option<Vec<String>>,

  /// Extensions to exclude from processing.
  /// Ignored if `include` is specified.
  #[serde(default)]
  pub exclude: Vec<String>,
}

/// Configuration for license detection behavior.
///
/// This allows users to configure how license detection is performed,
/// including enabling strict content-based detection for more accurate
/// license verification.
#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
pub struct DetectionConfig {
  /// Enable strict content-based license detection.
  /// When enabled, uses `ContentBasedLicenseDetector` which compares actual
  /// license text instead of just checking for "copyright" keyword.
  /// More accurate but slower.
  #[serde(default)]
  pub strict: bool,
}

/// A comment style entry that can be either a full definition or an alias
/// to a built-in style.
///
/// In config files, users can write either:
/// - `cjs = { top = "/*!", middle = " * ", bottom = " */" }` (full definition)
/// - `cjs = "js"` (alias referencing a built-in extension's style)
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum CommentStyleEntry {
  /// An alias referencing a built-in extension's comment style (e.g., "js").
  Alias(String),
  /// A full inline comment style definition.
  Full(CommentStyleConfig),
}

/// Intermediate raw config for deserialization before alias resolution.
#[derive(Debug, Deserialize)]
struct RawConfig {
  #[serde(default, rename = "license-file")]
  license_file: Option<PathBuf>,

  #[serde(default, rename = "comment-styles")]
  comment_styles: HashMap<String, CommentStyleEntry>,

  #[serde(default)]
  filenames: HashMap<String, CommentStyleEntry>,

  #[serde(default)]
  extensions: ExtensionConfig,

  #[serde(default)]
  detection: DetectionConfig,
}

impl RawConfig {
  /// Validate raw config entries before alias resolution.
  ///
  /// Checks that extension keys don't include a leading dot.
  fn validate(&self) -> Result<(), ConfigError> {
    for ext in self.comment_styles.keys() {
      if ext.starts_with('.') {
        return Err(ConfigError::InvalidCommentStyle {
          extension: ext.clone(),
          message: "extension should not include leading dot".to_string(),
        });
      }
    }

    Ok(())
  }

  /// Resolve all alias entries to full `CommentStyleConfig` values.
  fn resolve(self) -> Result<Config, ConfigError> {
    let comment_styles = self
      .comment_styles
      .into_iter()
      .map(|(key, entry)| {
        let style = resolve_entry(&key, entry)?;
        Ok((key, style))
      })
      .collect::<Result<HashMap<_, _>, ConfigError>>()?;

    let filenames = self
      .filenames
      .into_iter()
      .map(|(key, entry)| {
        let style = resolve_entry(&key, entry)?;
        Ok((key, style))
      })
      .collect::<Result<HashMap<_, _>, ConfigError>>()?;

    Ok(Config {
      license_file: self.license_file,
      comment_styles,
      filenames,
      extensions: self.extensions,
      detection: self.detection,
    })
  }
}

/// Resolve a single `CommentStyleEntry` to a `CommentStyleConfig`.
fn resolve_entry(key: &str, entry: CommentStyleEntry) -> Result<CommentStyleConfig, ConfigError> {
  match entry {
    CommentStyleEntry::Full(config) => Ok(config),
    CommentStyleEntry::Alias(alias) => {
      let style = get_builtin_style_for_extension(&alias).ok_or_else(|| ConfigError::InvalidCommentStyle {
        extension: key.to_string(),
        message: format!("unknown built-in style '{alias}' — no built-in comment style exists for that extension"),
      })?;
      Ok(CommentStyleConfig {
        top: style.top,
        middle: style.middle,
        bottom: style.bottom,
      })
    }
  }
}

/// Main configuration struct for edlicense.
///
/// This struct is loaded from a `.edlicense.toml` file and contains all
/// user-configurable options for comment styles and extension filtering.
#[derive(Debug, Default, Deserialize)]
pub struct Config {
  /// License template to use when `--license-file` is not given. A relative
  /// path in the config file is relative to that file, so it means the same
  /// thing from any directory; `Config::load` resolves it.
  #[serde(default, rename = "license-file")]
  pub license_file: Option<PathBuf>,

  /// Custom comment styles for file extensions.
  /// Keys are file extensions without the leading dot (e.g., "java", "xyz").
  #[serde(default, rename = "comment-styles")]
  pub comment_styles: HashMap<String, CommentStyleConfig>,

  /// Filename-specific comment style overrides.
  /// Keys are exact filenames or glob patterns (e.g., "Justfile",
  /// "*.cmake.in").
  #[serde(default)]
  pub filenames: HashMap<String, CommentStyleConfig>,

  /// Extension-based file filtering configuration.
  #[serde(default)]
  pub extensions: ExtensionConfig,

  /// License detection configuration.
  #[serde(default)]
  pub detection: DetectionConfig,
}

/// Error type for configuration operations.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
  /// The config file could not be read.
  #[error("Failed to read config file '{path}': {source}")]
  ReadError { path: PathBuf, source: std::io::Error },

  /// The config file contains invalid TOML.
  #[error("Failed to parse config file '{path}': {source}")]
  ParseError { path: PathBuf, source: toml::de::Error },

  /// A comment style configuration is invalid.
  #[error("Invalid comment style for '{extension}': {message}")]
  InvalidCommentStyle { extension: String, message: String },
}

/// CLI overrides for comment styles.
///
/// This struct collects comment style overrides specified via CLI flags.
#[derive(Debug, Default)]
pub struct CliOverrides {
  /// Comment style overrides from --comment-style flags.
  /// Keys are extensions (without leading dot), values are line-comment
  /// prefixes.
  pub comment_styles: HashMap<String, CommentStyleConfig>,
}

impl CliOverrides {
  /// Create a new empty CLI overrides struct.
  pub fn new() -> Self {
    Self::default()
  }

  /// Parse a single `EXT:STYLE` string and add it to the overrides.
  ///
  /// # Arguments
  ///
  /// * `value` - A string in the format "EXT:STYLE" (e.g., "java:// ")
  ///
  /// # Returns
  ///
  /// `Ok(())` if parsing succeeds, or an error message if the format is
  /// invalid.
  pub fn parse_comment_style(&mut self, value: &str) -> Result<(), String> {
    // Find the first colon - everything before is the extension, everything after
    // is the style
    let colon_pos = value.find(':').ok_or_else(|| {
      format!(
        "Invalid comment-style format '{}': expected EXT:STYLE (e.g., 'java:// ')",
        value
      )
    })?;

    let ext = &value[..colon_pos];
    let style = &value[colon_pos + 1..];

    if ext.is_empty() {
      return Err(format!(
        "Invalid comment-style format '{}': extension cannot be empty",
        value
      ));
    }

    if style.is_empty() {
      return Err(format!(
        "Invalid comment-style format '{}': style cannot be empty",
        value
      ));
    }

    // Validate extension doesn't have a leading dot
    let ext = if let Some(stripped) = ext.strip_prefix('.') {
      stripped
    } else {
      ext
    };

    self
      .comment_styles
      .insert(ext.to_lowercase(), CommentStyleConfig::line(style));

    Ok(())
  }

  /// Parse multiple `EXT:STYLE` strings from CLI arguments.
  ///
  /// # Arguments
  ///
  /// * `values` - A slice of strings in the format "EXT:STYLE"
  ///
  /// # Returns
  ///
  /// `Ok(CliOverrides)` containing all parsed overrides, or an error if any
  /// format is invalid.
  pub fn from_cli_args(values: &[String]) -> Result<Self, String> {
    let mut overrides = Self::new();
    for value in values {
      overrides.parse_comment_style(value)?;
    }
    Ok(overrides)
  }
}

impl Config {
  /// Load configuration from a file.
  ///
  /// # Arguments
  ///
  /// * `path` - Path to the configuration file
  ///
  /// # Returns
  ///
  /// The loaded configuration, or an error if the file cannot be read or
  /// parsed.
  pub fn load(path: &Path) -> Result<Self, ConfigError> {
    info!("Loading config from: {}", path.display());

    let content = std::fs::read_to_string(path).map_err(|e| ConfigError::ReadError {
      path: path.to_path_buf(),
      source: e,
    })?;

    let raw: RawConfig = toml::from_str(&content).map_err(|e| ConfigError::ParseError {
      path: path.to_path_buf(),
      source: e,
    })?;

    raw.validate()?;

    let config = raw.resolve()?;

    config.validate()?;

    // Normalize keys to lowercase for case-insensitive matching
    let mut config = config.normalize();

    // `join` keeps an absolute path as it is.
    if let (Some(license_file), Some(config_dir)) = (config.license_file.take(), path.parent()) {
      config.license_file = Some(config_dir.join(license_file));
    }

    debug!("Loaded {} comment style overrides", config.comment_styles.len());

    Ok(config)
  }

  /// Validate the resolved configuration.
  ///
  /// Checks that extension filter entries don't include a leading dot.
  /// Comment style and extension key validation is handled by
  /// `RawConfig::validate` before resolution.
  fn validate(&self) -> Result<(), ConfigError> {
    // Validate extension filter entries
    if let Some(ref include) = self.extensions.include {
      for ext in include {
        if ext.starts_with('.') {
          return Err(ConfigError::InvalidCommentStyle {
            extension: ext.clone(),
            message: "extension in include list should not include leading dot".to_string(),
          });
        }
      }
    }

    for ext in &self.extensions.exclude {
      if ext.starts_with('.') {
        return Err(ConfigError::InvalidCommentStyle {
          extension: ext.clone(),
          message: "extension in exclude list should not include leading dot".to_string(),
        });
      }
    }

    Ok(())
  }

  /// Check if the configuration has any comment style overrides.
  #[cfg(test)]
  pub fn has_overrides(&self) -> bool {
    !self.comment_styles.is_empty() || !self.filenames.is_empty()
  }

  /// Check if the configuration has any extension filtering.
  #[cfg(test)]
  pub const fn has_extension_filter(&self) -> bool {
    self.extensions.include.is_some() || !self.extensions.exclude.is_empty()
  }

  /// Normalize configuration keys to lowercase for case-insensitive matching.
  ///
  /// This ensures that config keys like "Justfile" or "CMakeLists.txt" will
  /// match the lowercased filenames used during lookup.
  fn normalize(self) -> Self {
    let comment_styles = self
      .comment_styles
      .into_iter()
      .map(|(k, v)| (k.to_lowercase(), v))
      .collect();

    let filenames = self.filenames.into_iter().map(|(k, v)| (k.to_lowercase(), v)).collect();

    Self {
      comment_styles,
      filenames,
      license_file: self.license_file,
      extensions: self.extensions,
      detection: self.detection,
    }
  }

  /// Merge CLI overrides into this config.
  ///
  /// CLI overrides take precedence over config file settings. This method
  /// updates the config in-place with any overrides specified via CLI flags.
  ///
  /// # Arguments
  ///
  /// * `overrides` - CLI overrides to merge into this config
  pub fn merge_cli_overrides(&mut self, overrides: CliOverrides) {
    // CLI comment style overrides take precedence over config file
    for (ext, style) in overrides.comment_styles {
      debug!("CLI override for extension '{}': {:?}", ext, style.middle);
      self.comment_styles.insert(ext, style);
    }
  }
}

/// Discover the configuration file path.
///
/// The configuration file is discovered in the following order:
/// 1. Path specified via `--config` flag (passed as `explicit_path`)
/// 2. Path specified via `EDLICENSE_CONFIG` environment variable
/// 3. `.edlicense.toml` in the workspace root
///
/// # Arguments
///
/// * `explicit_path` - Optional explicit path from CLI flag
/// * `workspace_root` - The workspace root directory
///
/// # Returns
///
/// The path to the configuration file, or `None` if no config file is found.
pub fn discover_config_path(explicit_path: Option<&Path>, workspace_root: &Path) -> Option<PathBuf> {
  // 1. Explicit path from CLI takes highest priority
  if let Some(path) = explicit_path {
    if path.exists() {
      info!("Using explicit config path: {}", path.display());
      return Some(path.to_path_buf());
    }
    info!("Explicit config path does not exist: {}", path.display());
    return None;
  }

  // 2. Check environment variable
  if let Ok(env_path) = std::env::var(CONFIG_ENV_VAR) {
    let path = PathBuf::from(&env_path);
    if path.exists() {
      info!("Using config from {}: {}", CONFIG_ENV_VAR, path.display());
      return Some(path);
    }
    info!("{} path does not exist: {}", CONFIG_ENV_VAR, env_path);
  }

  // 3. Check workspace root
  let workspace_config = workspace_root.join(DEFAULT_CONFIG_FILENAME);
  if workspace_config.exists() {
    info!("Using workspace config: {}", workspace_config.display());
    return Some(workspace_config);
  }

  debug!("No config file found");
  None
}

/// Load configuration from the discovered path, or return a default config.
///
/// # Arguments
///
/// * `explicit_path` - Optional explicit path from CLI flag
/// * `workspace_root` - The workspace root directory
/// * `no_config` - If true, skip config file discovery and use defaults
///
/// # Returns
///
/// The loaded configuration, or a default configuration if no config file is
/// found.
pub fn load_config(explicit_path: Option<&Path>, workspace_root: &Path, no_config: bool) -> Result<Option<Config>> {
  if no_config {
    debug!("Config file discovery disabled (--no-config)");
    return Ok(None);
  }

  // A config file that was asked for must exist. Falling back to another one, or
  // to none, would silently check with the wrong settings.
  if let Some(path) = explicit_path {
    if !path.exists() {
      bail!("Config file not found: {}", path.display());
    }
  } else if let Some(path) = std::env::var_os(CONFIG_ENV_VAR).filter(|path| !path.is_empty()) {
    let path = PathBuf::from(path);
    if !path.exists() {
      bail!("Config file not found: {} (from {CONFIG_ENV_VAR})", path.display());
    }
  }

  match discover_config_path(explicit_path, workspace_root) {
    Some(path) => {
      let config = Config::load(&path).with_context(|| format!("Failed to load config from {}", path.display()))?;
      Ok(Some(config))
    }
    None => Ok(None),
  }
}

#[cfg(test)]
mod tests {
  use tempfile::TempDir;

  use super::*;

  #[test]
  fn test_parse_valid_config() {
    let config_content = concat!(
      "[comment-styles]\n",
      "java = { middle = \"// \" }\n",
      "xyz = { top = \"/*\", middle = \" * \", bottom = \" */\" }\n",
      "acme = { middle = \"## \" }\n",
      "\n",
      "[filenames]\n",
      "\"Justfile\" = { middle = \"# \" }\n",
    );

    let config: Config = toml::from_str(config_content).expect("valid config should parse");

    assert_eq!(config.comment_styles.len(), 3);
    assert_eq!(config.filenames.len(), 1);

    let java_style = config.comment_styles.get("java").expect("java should exist");
    assert_eq!(java_style.top, "");
    assert_eq!(java_style.middle, "// ");
    assert_eq!(java_style.bottom, "");

    let xyz_style = config.comment_styles.get("xyz").expect("xyz should exist");
    assert_eq!(xyz_style.top, "/*");
    assert_eq!(xyz_style.middle, " * ");
    assert_eq!(xyz_style.bottom, " */");
  }

  #[test]
  fn test_parse_empty_config() {
    let config_content = "";
    let config: Config = toml::from_str(config_content).expect("empty config should parse");

    assert!(config.comment_styles.is_empty());
    assert!(config.filenames.is_empty());
  }

  #[test]
  fn test_empty_middle_is_allowed() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(
      &config_path,
      concat!(
        "[comment-styles]\n",
        "custom = { top = \"{#\", middle = \"\", bottom = \"#}\" }\n",
      ),
    )
    .expect("write config");

    let config = Config::load(&config_path).expect("empty middle should be allowed");
    let style = config.comment_styles.get("custom").expect("custom should exist");
    assert_eq!(style.top, "{#");
    assert_eq!(style.middle, "");
    assert_eq!(style.bottom, "#}");
  }

  #[test]
  fn test_validate_leading_dot() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(
      &config_path,
      concat!("[comment-styles]\n", "\".bad\" = { middle = \"// \" }\n",),
    )
    .expect("write config");

    let result = Config::load(&config_path);
    assert!(result.is_err());
    let err = result.expect_err("should fail");
    assert!(matches!(err, ConfigError::InvalidCommentStyle { .. }));
  }

  #[test]
  fn test_load_config_from_file() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(
      &config_path,
      concat!("[comment-styles]\n", "custom = { middle = \"## \" }\n",),
    )
    .expect("write config");

    let config = Config::load(&config_path).expect("load should succeed");
    assert_eq!(config.comment_styles.len(), 1);
    assert!(config.comment_styles.contains_key("custom"));
  }

  #[test]
  fn test_license_file_is_relative_to_the_config_file() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");
    std::fs::write(&config_path, "license-file = \"legal/header.txt\"\n").expect("write config");

    let config = Config::load(&config_path).expect("load should succeed");
    assert_eq!(config.license_file, Some(temp_dir.path().join("legal/header.txt")));
  }

  #[test]
  fn test_load_config_errors_when_explicit_path_is_missing() {
    let temp_dir = TempDir::new().expect("create temp dir");
    std::fs::write(temp_dir.path().join(DEFAULT_CONFIG_FILENAME), "").expect("write config");

    let missing = temp_dir.path().join("missing.toml");
    assert!(load_config(Some(&missing), temp_dir.path(), false).is_err());
    assert!(load_config(None, temp_dir.path(), false).is_ok());
  }

  #[test]
  fn test_load_config_file_not_found() {
    let result = Config::load(Path::new("/nonexistent/path/.edlicense.toml"));
    assert!(result.is_err());
    assert!(matches!(
      result.expect_err("should fail"),
      ConfigError::ReadError { .. }
    ));
  }

  #[test]
  fn test_discover_config_explicit_path() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join("custom-config.toml");
    std::fs::write(&config_path, "").expect("write config");

    let workspace_root = temp_dir.path();
    let result = discover_config_path(Some(&config_path), workspace_root);

    assert_eq!(result, Some(config_path));
  }

  #[test]
  fn test_discover_config_workspace_root() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(DEFAULT_CONFIG_FILENAME);
    std::fs::write(&config_path, "").expect("write config");

    let result = discover_config_path(None, temp_dir.path());

    assert_eq!(result, Some(config_path));
  }

  #[test]
  fn test_discover_config_none_found() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let result = discover_config_path(None, temp_dir.path());

    assert!(result.is_none());
  }

  #[test]
  fn test_comment_style_config_helpers() {
    let line_style = CommentStyleConfig::line("// ");
    assert_eq!(line_style.top, "");
    assert_eq!(line_style.middle, "// ");
    assert_eq!(line_style.bottom, "");

    let block_style = CommentStyleConfig::block("/*", " * ", " */");
    assert_eq!(block_style.top, "/*");
    assert_eq!(block_style.middle, " * ");
    assert_eq!(block_style.bottom, " */");
  }

  #[test]
  fn test_has_overrides() {
    let empty_config = Config::default();
    assert!(!empty_config.has_overrides());

    let config_with_styles = Config {
      license_file: None,
      comment_styles: {
        let mut map = HashMap::new();
        map.insert("rs".to_string(), CommentStyleConfig::line("// "));
        map
      },
      filenames: HashMap::new(),
      extensions: ExtensionConfig::default(),
      detection: DetectionConfig::default(),
    };
    assert!(config_with_styles.has_overrides());

    let config_with_filenames = Config {
      license_file: None,
      comment_styles: HashMap::new(),
      filenames: {
        let mut map = HashMap::new();
        map.insert("Makefile".to_string(), CommentStyleConfig::line("# "));
        map
      },
      extensions: ExtensionConfig::default(),
      detection: DetectionConfig::default(),
    };
    assert!(config_with_filenames.has_overrides());
  }

  #[test]
  fn test_load_normalizes_keys_to_lowercase() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    // Config with mixed-case keys
    std::fs::write(
      &config_path,
      concat!(
        "[comment-styles]\n",
        "RS = { middle = \"// \" }\n",
        "Java = { middle = \"// \" }\n",
        "\n",
        "[filenames]\n",
        "\"Justfile\" = { middle = \"# \" }\n",
        "\"CMakeLists.txt\" = { middle = \"# \" }\n",
      ),
    )
    .expect("write config");

    let config = Config::load(&config_path).expect("load should succeed");

    // Extension keys should be lowercased
    assert!(config.comment_styles.contains_key("rs"));
    assert!(config.comment_styles.contains_key("java"));
    assert!(!config.comment_styles.contains_key("RS"));
    assert!(!config.comment_styles.contains_key("Java"));

    // Filename keys should be lowercased
    assert!(config.filenames.contains_key("justfile"));
    assert!(config.filenames.contains_key("cmakelists.txt"));
    assert!(!config.filenames.contains_key("Justfile"));
    assert!(!config.filenames.contains_key("CMakeLists.txt"));
  }

  #[test]
  fn test_parse_config_with_extensions() {
    let config_content = concat!(
      "[comment-styles]\n",
      "rs = { middle = \"// \" }\n",
      "\n",
      "[extensions]\n",
      "include = [\"rs\", \"go\"]\n",
    );

    let config: Config = toml::from_str(config_content).expect("config should parse");

    assert!(config.extensions.include.is_some());
    let include = config.extensions.include.as_ref().expect("include should exist");
    assert_eq!(include.len(), 2);
    assert!(include.contains(&"rs".to_string()));
    assert!(include.contains(&"go".to_string()));
  }

  #[test]
  fn test_parse_config_with_exclude() {
    let config_content = concat!("[extensions]\n", "exclude = [\"min.js\", \"pb.go\"]\n",);

    let config: Config = toml::from_str(config_content).expect("config should parse");

    assert!(config.extensions.include.is_none());
    assert_eq!(config.extensions.exclude.len(), 2);
    assert!(config.extensions.exclude.contains(&"min.js".to_string()));
    assert!(config.extensions.exclude.contains(&"pb.go".to_string()));
  }

  #[test]
  fn test_validate_extension_include_leading_dot() {
    let config = Config {
      license_file: None,
      comment_styles: HashMap::new(),
      filenames: HashMap::new(),
      extensions: ExtensionConfig {
        include: Some(vec![".rs".to_string()]),
        exclude: Vec::new(),
      },
      detection: DetectionConfig::default(),
    };

    let result = config.validate();
    assert!(result.is_err());
    let err = result.expect_err("should fail");
    assert!(matches!(err, ConfigError::InvalidCommentStyle { .. }));
  }

  #[test]
  fn test_validate_extension_exclude_leading_dot() {
    let config = Config {
      license_file: None,
      comment_styles: HashMap::new(),
      filenames: HashMap::new(),
      extensions: ExtensionConfig {
        include: None,
        exclude: vec![".js".to_string()],
      },
      detection: DetectionConfig::default(),
    };

    let result = config.validate();
    assert!(result.is_err());
    let err = result.expect_err("should fail");
    assert!(matches!(err, ConfigError::InvalidCommentStyle { .. }));
  }

  #[test]
  fn test_has_extension_filter() {
    let empty_config = Config::default();
    assert!(!empty_config.has_extension_filter());

    let config_with_include = Config {
      license_file: None,
      comment_styles: HashMap::new(),
      filenames: HashMap::new(),
      extensions: ExtensionConfig {
        include: Some(vec!["rs".to_string()]),
        exclude: Vec::new(),
      },
      detection: DetectionConfig::default(),
    };
    assert!(config_with_include.has_extension_filter());

    let config_with_exclude = Config {
      license_file: None,
      comment_styles: HashMap::new(),
      filenames: HashMap::new(),
      extensions: ExtensionConfig {
        include: None,
        exclude: vec!["js".to_string()],
      },
      detection: DetectionConfig::default(),
    };
    assert!(config_with_exclude.has_extension_filter());
  }

  #[test]
  fn test_cli_overrides_parse_valid() {
    let mut overrides = CliOverrides::new();
    overrides.parse_comment_style("java:// ").expect("should parse");

    assert!(overrides.comment_styles.contains_key("java"));
    let style = overrides.comment_styles.get("java").expect("java should exist");
    assert_eq!(style.middle, "// ");
    assert_eq!(style.top, "");
    assert_eq!(style.bottom, "");
  }

  #[test]
  fn test_cli_overrides_parse_with_leading_dot() {
    let mut overrides = CliOverrides::new();
    overrides.parse_comment_style(".java:// ").expect("should parse");

    // Leading dot should be stripped
    assert!(overrides.comment_styles.contains_key("java"));
    assert!(!overrides.comment_styles.contains_key(".java"));
  }

  #[test]
  fn test_cli_overrides_parse_hash_style() {
    let mut overrides = CliOverrides::new();
    overrides.parse_comment_style("xyz:# ").expect("should parse");

    let style = overrides.comment_styles.get("xyz").expect("xyz should exist");
    assert_eq!(style.middle, "# ");
  }

  #[test]
  fn test_cli_overrides_parse_style_with_colons() {
    // Style that itself contains a colon should work
    let mut overrides = CliOverrides::new();
    overrides.parse_comment_style("foo::: ").expect("should parse");

    let style = overrides.comment_styles.get("foo").expect("foo should exist");
    assert_eq!(style.middle, ":: ");
  }

  #[test]
  fn test_cli_overrides_parse_missing_colon() {
    let mut overrides = CliOverrides::new();
    let result = overrides.parse_comment_style("java");

    assert!(result.is_err());
    assert!(result.expect_err("should fail").contains("expected EXT:STYLE"));
  }

  #[test]
  fn test_cli_overrides_parse_empty_extension() {
    let mut overrides = CliOverrides::new();
    let result = overrides.parse_comment_style(":// ");

    assert!(result.is_err());
    assert!(result.expect_err("should fail").contains("extension cannot be empty"));
  }

  #[test]
  fn test_cli_overrides_parse_empty_style() {
    let mut overrides = CliOverrides::new();
    let result = overrides.parse_comment_style("java:");

    assert!(result.is_err());
    assert!(result.expect_err("should fail").contains("style cannot be empty"));
  }

  #[test]
  fn test_cli_overrides_from_cli_args() {
    let args = vec!["java:// ".to_string(), "xyz:# ".to_string()];
    let overrides = CliOverrides::from_cli_args(&args).expect("should parse");

    assert_eq!(overrides.comment_styles.len(), 2);
    assert!(overrides.comment_styles.contains_key("java"));
    assert!(overrides.comment_styles.contains_key("xyz"));
  }

  #[test]
  fn test_cli_overrides_from_cli_args_case_insensitive() {
    let args = vec!["JAVA:// ".to_string(), "Xyz:# ".to_string()];
    let overrides = CliOverrides::from_cli_args(&args).expect("should parse");

    // Keys should be lowercased
    assert!(overrides.comment_styles.contains_key("java"));
    assert!(overrides.comment_styles.contains_key("xyz"));
    assert!(!overrides.comment_styles.contains_key("JAVA"));
    assert!(!overrides.comment_styles.contains_key("Xyz"));
  }

  #[test]
  fn test_cli_overrides_from_cli_args_empty() {
    let args: Vec<String> = vec![];
    let overrides = CliOverrides::from_cli_args(&args).expect("should parse");

    assert!(overrides.comment_styles.is_empty());
  }

  #[test]
  fn test_merge_cli_overrides_into_empty_config() {
    let mut config = Config::default();
    let mut overrides = CliOverrides::new();
    overrides.parse_comment_style("java:// ").expect("should parse");

    config.merge_cli_overrides(overrides);

    assert!(config.comment_styles.contains_key("java"));
    let style = config.comment_styles.get("java").expect("java should exist");
    assert_eq!(style.middle, "// ");
  }

  #[test]
  fn test_merge_cli_overrides_takes_precedence() {
    // Create a config with java using block comments
    let mut config = Config {
      license_file: None,
      comment_styles: {
        let mut map = HashMap::new();
        map.insert("java".to_string(), CommentStyleConfig::block("/*", " * ", " */"));
        map
      },
      filenames: HashMap::new(),
      extensions: ExtensionConfig::default(),
      detection: DetectionConfig::default(),
    };

    // CLI override changes java to line comments
    let mut overrides = CliOverrides::new();
    overrides.parse_comment_style("java:// ").expect("should parse");

    config.merge_cli_overrides(overrides);

    // CLI should take precedence
    let style = config.comment_styles.get("java").expect("java should exist");
    assert_eq!(style.top, "");
    assert_eq!(style.middle, "// ");
    assert_eq!(style.bottom, "");
  }

  #[test]
  fn test_merge_cli_overrides_preserves_other_config() {
    // Create a config with java and python
    let mut config = Config {
      license_file: None,
      comment_styles: {
        let mut map = HashMap::new();
        map.insert("java".to_string(), CommentStyleConfig::block("/*", " * ", " */"));
        map.insert("py".to_string(), CommentStyleConfig::line("# "));
        map
      },
      filenames: HashMap::new(),
      extensions: ExtensionConfig::default(),
      detection: DetectionConfig::default(),
    };

    // CLI override only changes java
    let mut overrides = CliOverrides::new();
    overrides.parse_comment_style("java:// ").expect("should parse");

    config.merge_cli_overrides(overrides);

    // Python should be unchanged
    let py_style = config.comment_styles.get("py").expect("py should exist");
    assert_eq!(py_style.middle, "# ");

    // Java should be changed
    let java_style = config.comment_styles.get("java").expect("java should exist");
    assert_eq!(java_style.middle, "// ");
  }

  #[test]
  fn test_alias_resolves_to_builtin_style() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(
      &config_path,
      concat!("[comment-styles]\n", "cjs = \"js\"\n", "mts = \"ts\"\n",),
    )
    .expect("write config");

    let config = Config::load(&config_path).expect("load should succeed");

    // cjs should resolve to the JS built-in style (/*! block style)
    let cjs_style = config.comment_styles.get("cjs").expect("cjs should exist");
    assert_eq!(cjs_style.top, "/*!");
    assert_eq!(cjs_style.middle, " * ");
    assert_eq!(cjs_style.bottom, " */");

    // mts should also resolve to the TS built-in style (same as JS)
    let mts_style = config.comment_styles.get("mts").expect("mts should exist");
    assert_eq!(mts_style.top, "/*!");
    assert_eq!(mts_style.middle, " * ");
    assert_eq!(mts_style.bottom, " */");
  }

  #[test]
  fn test_alias_unknown_extension_errors() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(&config_path, concat!("[comment-styles]\n", "cjs = \"nonexistent\"\n",)).expect("write config");

    let result = Config::load(&config_path);
    assert!(result.is_err());
    let err = result.expect_err("should fail");
    assert!(matches!(err, ConfigError::InvalidCommentStyle { .. }));
    let msg = err.to_string();
    assert!(msg.contains("nonexistent"), "error should mention the bad alias: {msg}");
  }

  #[test]
  fn test_mixed_alias_and_full_config() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(
      &config_path,
      concat!(
        "[comment-styles]\n",
        "cjs = \"js\"\n",
        "custom = { top = \"/*\", middle = \" * \", bottom = \" */\" }\n",
      ),
    )
    .expect("write config");

    let config = Config::load(&config_path).expect("load should succeed");

    // Alias entry
    let cjs_style = config.comment_styles.get("cjs").expect("cjs should exist");
    assert_eq!(cjs_style.top, "/*!");
    assert_eq!(cjs_style.middle, " * ");

    // Full entry
    let custom_style = config.comment_styles.get("custom").expect("custom should exist");
    assert_eq!(custom_style.top, "/*");
    assert_eq!(custom_style.middle, " * ");
    assert_eq!(custom_style.bottom, " */");
  }

  #[test]
  fn test_filename_alias_resolves_to_builtin_style() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(&config_path, concat!("[filenames]\n", "\"Justfile\" = \"sh\"\n",)).expect("write config");

    let config = Config::load(&config_path).expect("load should succeed");

    let style = config.filenames.get("justfile").expect("justfile should exist");
    assert_eq!(style.top, "");
    assert_eq!(style.middle, "# ");
    assert_eq!(style.bottom, "");
  }

  #[test]
  fn test_alias_builtin_with_empty_middle() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    // j2 is a built-in with empty middle: {#, "", #}
    std::fs::write(&config_path, concat!("[comment-styles]\n", "jinja = \"j2\"\n",)).expect("write config");

    let config = Config::load(&config_path).expect("alias to j2 should succeed");
    let style = config.comment_styles.get("jinja").expect("jinja should exist");
    assert_eq!(style.top, "{#");
    assert_eq!(style.middle, "");
    assert_eq!(style.bottom, "#}");
  }

  #[test]
  fn test_detection_config_default() {
    let config = DetectionConfig::default();
    assert!(!config.strict);
  }

  #[test]
  fn test_parse_config_with_detection_strict() {
    let config_content = concat!("[detection]\n", "strict = true\n",);

    let config: Config = toml::from_str(config_content).expect("config should parse");
    assert!(config.detection.strict);
  }

  #[test]
  fn test_parse_config_with_detection_strict_false() {
    let config_content = concat!("[detection]\n", "strict = false\n",);

    let config: Config = toml::from_str(config_content).expect("config should parse");
    assert!(!config.detection.strict);
  }

  #[test]
  fn test_parse_config_without_detection_section() {
    let config_content = concat!("[comment-styles]\n", "rs = { middle = \"// \" }\n",);

    let config: Config = toml::from_str(config_content).expect("config should parse");
    assert!(!config.detection.strict);
  }

  #[test]
  fn test_load_config_with_detection_section() {
    let temp_dir = TempDir::new().expect("create temp dir");
    let config_path = temp_dir.path().join(".edlicense.toml");

    std::fs::write(
      &config_path,
      concat!(
        "[comment-styles]\n",
        "rs = { middle = \"// \" }\n",
        "\n",
        "[detection]\n",
        "strict = true\n",
      ),
    )
    .expect("write config");

    let config = Config::load(&config_path).expect("load should succeed");
    assert!(config.detection.strict);
    assert!(config.comment_styles.contains_key("rs"));
  }
}
