//! # edlicense
//!
//! A tool that ensures source code files have copyright license headers.

mod cli;
mod config;
mod diff;
mod file_filter;
mod git;
mod ignore;
mod json_output;
mod license_detection;
mod logging;
mod output;
mod processor;
mod report;
mod templates;
mod tree;
mod workspace;

use crate::cli::{Cli, run_check};

fn main() {
  // Handle shell completions via COMPLETE=<shell> environment variable
  clap_complete::CompleteEnv::with_factory(Cli::command).complete();

  let cli = Cli::parse_args();
  let error_exit_code = cli.check_args.error_exit_code();
  if let Err(e) = run_check(cli.check_args) {
    eprintln!("Error: {e:?}");
    std::process::exit(error_exit_code);
  }
}
