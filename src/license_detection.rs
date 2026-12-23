//! # License Detection Module
//!
//! This module contains the interfaces and implementations for license
//! detection algorithms. It allows for easily replacing the license detection
//! algorithm without modifying the processor.

/// Trait for license detectors.
///
/// Implementations of this trait are responsible for determining whether a file
/// already contains a license header based on its content.
pub trait LicenseDetector: Send + Sync {
  /// Checks if the content already has a license header.
  ///
  /// # Parameters
  ///
  /// * `content` - The file content to check
  ///
  /// # Returns
  ///
  /// `true` if the content appears to have a license header, `false` otherwise.
  fn has_license(&self, content: &str) -> bool;
}

/// Default implementation of license detection.
///
/// This detector checks for the presence of the word "copyright" in the first
/// 1000 characters of the file content, case-insensitive.
///
/// This is based on addlicense's implementation of this functionality.
pub struct SimpleLicenseDetector;

impl SimpleLicenseDetector {
  /// Number of bytes to check at the beginning of files for license headers.
  const CHECK_LENGTH: usize = 1000;

  /// Creates a new DefaultLicenseDetector.
  pub const fn new() -> Self {
    SimpleLicenseDetector
  }
}

impl Default for SimpleLicenseDetector {
  fn default() -> Self {
    Self::new()
  }
}

impl LicenseDetector for SimpleLicenseDetector {
  /// Checks if the content already has a license header.
  ///
  /// The check is case-insensitive and only examines the first 1000 bytes
  /// of the file for performance reasons, as license headers are typically
  /// at the beginning of files.
  ///
  /// This implementation uses zero-allocation byte-level comparison for
  /// optimal performance.
  fn has_license(&self, content: &str) -> bool {
    // Take the first CHECK_LENGTH bytes (or less if the file is shorter)
    let check_len = std::cmp::min(content.len(), Self::CHECK_LENGTH);
    let bytes = content.as_bytes();
    let check_bytes = &bytes[..check_len];

    // Case-insensitive search for "copyright" without allocation.
    // Uses byte-level comparison with eq_ignore_ascii_case which is O(n)
    // and avoids the String allocation from to_lowercase().
    check_bytes.windows(9).any(|w| w.eq_ignore_ascii_case(b"copyright"))
  }
}

/// Content-based license detector implementation.
///
/// This detector looks for the words of the expected license text, in order and
/// with nothing between them, near the start of the file. Case, whitespace,
/// punctuation and comment markers are ignored, and any year or list or range of
/// years matches any other. This is more precise than just checking for the
/// presence of a keyword.
pub struct ContentBasedLicenseDetector {
  /// Pre-computed normalized license text
  normalized_license: String,

  /// The number of bytes to check at the beginning of files
  check_length: usize,

  /// Comment line prefixes that contain words, such as `REM `
  word_prefixes: Vec<String>,
}

impl ContentBasedLicenseDetector {
  /// Minimum default number of bytes to check at the beginning of files.
  const MIN_CHECK_LENGTH: usize = 2000;

  /// Creates a new ContentBasedLicenseDetector.
  ///
  /// # Parameters
  ///
  /// * `license_text` - The expected license text to look for in files
  /// * `check_length` - The number of bytes to check at the beginning of files. By default this is 2000, or more if the
  ///   license is long.
  ///
  /// # Returns
  ///
  /// A new `ContentBasedLicenseDetector` instance.
  pub fn new(license_text: &str, check_length: Option<usize>) -> Self {
    // Comment markers can make a license of short lines up to about three times
    // as long, and a shebang or similar can come before it.
    let default_check_length = || Self::MIN_CHECK_LENGTH.max(license_text.len() * 3 + 500);

    ContentBasedLicenseDetector {
      normalized_license: Self::normalize(license_text),
      check_length: check_length.unwrap_or_else(default_check_length),
      word_prefixes: Vec::new(),
    }
  }

  /// Sets the comment line prefixes in use, so that headers are recognized when
  /// a prefix contains words, such as `REM ` or `dnl `.
  ///
  /// Prefixes that are only punctuation are ignored anyway and need not be given.
  ///
  /// # Parameters
  ///
  /// * `prefixes` - The `middle` part of each comment style
  pub fn with_comment_prefixes<'a>(mut self, prefixes: impl IntoIterator<Item = &'a str>) -> Self {
    self.word_prefixes = prefixes
      .into_iter()
      .filter(|prefix| prefix.contains(char::is_alphanumeric))
      .map(|prefix| prefix.trim_start().to_string())
      .collect();
    // Longest first, so that a prefix wins over a shorter one that it starts with
    self
      .word_prefixes
      .sort_unstable_by_key(|prefix| std::cmp::Reverse(prefix.len()));
    self.word_prefixes.dedup();
    self
  }

  /// Reduces text to its words, in a single pass:
  /// - Letters and digits are kept, with ASCII letters in lowercase
  /// - Everything else (whitespace, punctuation, comment markers) only separates words, and becomes one space
  /// - 4-digit numbers become "YEAR", and consecutive ones become a single "YEAR", so that "2020-2025" matches "2024"
  ///
  /// The result starts and ends with a space, so that a search for one
  /// normalized text in another only matches whole words.
  fn normalize(text: &str) -> String {
    const YEAR: &str = " YEAR";

    let bytes = text.as_bytes();
    let mut result = String::with_capacity(text.len() + 2);
    let mut at_separator = true;
    let mut i = 0;

    while i < bytes.len() {
      if bytes[i].is_ascii_alphanumeric() {
        let run_len = bytes[i..].iter().take_while(|b| b.is_ascii_alphanumeric()).count();
        let run = &text[i..i + run_len];
        i += run_len;

        let is_year = run_len == 4 && run.bytes().all(|b| b.is_ascii_digit());
        if is_year && at_separator && result.ends_with(YEAR) {
          at_separator = false;
          continue;
        }
        if at_separator {
          result.push(' ');
          at_separator = false;
        }
        if is_year {
          result.push_str("YEAR");
        } else {
          result.extend(run.bytes().map(|b| b.to_ascii_lowercase() as char));
        }
      } else if bytes[i].is_ascii() {
        at_separator = true;
        i += 1;
      } else {
        let Some(c) = text[i..].chars().next() else { break };
        i += c.len_utf8();
        if c.is_alphanumeric() {
          if at_separator {
            result.push(' ');
            at_separator = false;
          }
          result.push(c);
        } else {
          at_separator = true;
        }
      }
    }

    result.push(' ');
    result
  }

  /// Removes the first matching word prefix from each line.
  fn strip_word_prefixes(&self, text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for line in text.lines() {
      let line = line.trim();
      let rest = self.word_prefixes.iter().find_map(|prefix| {
        // An empty license line is only the prefix without its trailing space
        if line.eq_ignore_ascii_case(prefix.trim_end()) {
          return Some("");
        }
        let start = line.get(..prefix.len())?;
        start.eq_ignore_ascii_case(prefix).then(|| &line[prefix.len()..])
      });
      result.push_str(rest.unwrap_or(line));
      result.push('\n');
    }
    result
  }
}

impl LicenseDetector for ContentBasedLicenseDetector {
  /// Checks if the content already has a license header by comparing the
  /// normalized license text with the normalized beginning of the file.
  ///
  /// The comparison ignores:
  /// - Case differences
  /// - Whitespace differences
  /// - Punctuation, including comment markers
  /// - Which year or years are given
  ///
  /// # Parameters
  ///
  /// * `content` - The file content to check
  ///
  /// # Returns
  ///
  /// `true` if the file content appears to contain the license text, `false`
  /// otherwise. A license text without any words is never found.
  fn has_license(&self, content: &str) -> bool {
    if self.normalized_license.trim().is_empty() {
      return false;
    }

    let start = &content[..content.floor_char_boundary(self.check_length)];
    if Self::normalize(start).contains(&self.normalized_license) {
      return true;
    }

    !self.word_prefixes.is_empty()
      && Self::normalize(&self.strip_word_prefixes(start)).contains(&self.normalized_license)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_simple_license_detector() {
    let detector = SimpleLicenseDetector::new();

    // Test content with a license
    let content_with_license = "// Copyright (c) 2024 Test Company\n\nfn main() {}";
    assert!(detector.has_license(content_with_license));

    // Test content with a license in different format
    let content_with_license2 = "/* Copyright (C) 2024 Test Company */\n\nfn main() {}";
    assert!(detector.has_license(content_with_license2));

    // Test content without a license
    let content_without_license = "fn main() {\n    println!(\"No license in this code\");\n}";
    assert!(!detector.has_license(content_without_license));
  }

  #[test]
  fn test_content_based_license_detector() {
    // Define expected license text
    let license_text = "Copyright (c) 2025 Test Company\n\nThis is a test license.";

    // Create detector with default check length
    let detector = ContentBasedLicenseDetector::new(license_text, None);

    // Test content with exact license
    let content_with_exact_license =
      "// Copyright (c) 2025 Test Company\n//\n// This is a test license.\n\nfn main() {}";
    assert!(detector.has_license(content_with_exact_license));

    // Test content with differently formatted license (different comment style)
    let content_with_different_format =
      "/* Copyright (c) 2025 Test Company\n * \n * This is a test license.\n */\n\nfn main() {}";
    assert!(detector.has_license(content_with_different_format));

    // Test content with different spacing
    let content_with_different_spacing =
      "// Copyright  (c)  2025  Test   Company\n//\n//   This  is  a  test  license.\n\nfn main() {}";
    assert!(detector.has_license(content_with_different_spacing));

    // Test content with license but in a different year (should still match)
    let content_with_different_year =
      "// Copyright (c) 2024 Test Company\n//\n// This is a test license.\n\nfn main() {}";
    assert!(detector.has_license(content_with_different_year));

    // Test content without the license
    let content_without_license = "fn main() {\n    println!(\"This code has no license header\");\n}";
    assert!(!detector.has_license(content_without_license));

    // Test with incomplete license text
    let content_with_partial_license =
      "// Copyright (c) 2025 Test Company\n//\n// This is not the complete license.\n\nfn main() {}";
    assert!(!detector.has_license(content_with_partial_license));
  }

  #[test]
  fn test_normalize() {
    let cases = [
      ("Copyright 2025 Test", " copyright YEAR test "),
      ("  Hello   World  ", " hello world "),
      ("-- SQL comment", " sql comment "),
      ("(** OCaml *) {# Jinja #} % Erlang", " ocaml jinja erlang "),
      // Year ranges and lists match single years
      ("2020-2025 Test", " YEAR test "),
      ("2020, 2022 - 2025 Test", " YEAR test "),
      ("2020\u{2013}2025 Test", " YEAR test "),
      // Not years
      ("Version 12345 v2024 2024a", " version 12345 v2024 2024a "),
      // Letters outside ASCII are kept, symbols are not
      ("\u{FEFF}\u{a9}2024 Café Ünal", " YEAR café Ünal "),
      ("2024年", " YEAR年 "),
      ("", " "),
      ("--- ***", " "),
    ];
    for (text, expected) in cases {
      assert_eq!(
        ContentBasedLicenseDetector::normalize(text),
        expected,
        "input: {text:?}"
      );
    }
  }

  #[test]
  fn test_content_based_matches_whole_words() {
    let detector = ContentBasedLicenseDetector::new("Copyright 2025 Acme", None);
    assert!(detector.has_license("// Copyright 2025 Acme.\n"));
    assert!(!detector.has_license("// Copyright 2025 Acmetronic\n"));
  }

  #[test]
  fn test_content_based_check_length_inside_multibyte_char() {
    let license = "Copyright 2025 Acme";
    for padding in 0..4 {
      let content = format!("// {license}\n// {}{}", "x".repeat(padding), "é😀".repeat(1000));
      assert!(ContentBasedLicenseDetector::new(license, None).has_license(&content));
      assert!(ContentBasedLicenseDetector::new(license, Some(50 + padding)).has_license(&content));
    }
  }

  #[test]
  fn test_content_based_long_license() {
    let license: String = (0..200).map(|i| format!("Clause {i} of the license.\n")).collect();
    assert!(license.len() > ContentBasedLicenseDetector::MIN_CHECK_LENGTH * 2);
    let header: String = license.lines().map(|line| format!("// {line}\n")).collect();

    let detector = ContentBasedLicenseDetector::new(&license, None);
    assert!(detector.has_license(&format!("#!/usr/bin/env foo\n\n{header}\nfn main() {{}}\n")));
    assert!(!detector.has_license(&header.replace("Clause 199", "Clause 0")));

    // An explicit check length is kept as given
    let detector = ContentBasedLicenseDetector::new(&license, Some(2000));
    assert!(!detector.has_license(&header));
  }

  #[test]
  fn test_content_based_license_without_words_is_never_found() {
    let detector = ContentBasedLicenseDetector::new(" \n---\n", None);
    assert!(!detector.has_license(""));
    assert!(!detector.has_license("// ---\nfn main() {}"));
  }

  #[test]
  fn test_content_based_word_prefixes() {
    let license = "Copyright 2025 Acme\n\nRemember the terms.";
    let batch = "@echo off\r\nREM Copyright 2025 Acme\r\nREM\r\nREM Remember the terms.\r\n\r\ndir\r\n";
    let plain = "// Copyright 2025 Acme\n//\n// Remember the terms.\n";

    let detector = ContentBasedLicenseDetector::new(license, None);
    assert!(!detector.has_license(batch));

    let detector = detector.with_comment_prefixes(["// ", "dnl ", "REM "]);
    assert!(detector.has_license(batch));
    assert!(detector.has_license(&batch.replace("REM", "rem")));
    assert!(detector.has_license(plain));
    assert!(!detector.has_license(&batch.replace("terms", "conditions")));
  }
}
