//! `prin`, the command-line interface, built on `engine`.
//!
//! `prin profile` runs a registered scenario headless and writes profiler schema v1, `prin profile diff` compares two
//! traces, and `prin profile show` prints one. `prin node check <file>` reports a node's problems at the author's
//! line, and `prin node guide` writes the node author's guide.

mod node;
mod profile;

use std::process::ExitCode;

use clap::{CommandFactory, Parser, Subcommand};

/// prin — the Principia command-line interface
#[derive(Parser)]
#[command(name = "prin")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run a fixed scenario headless and write its profiler trace; diff or show traces.
    Profile(profile::ProfileArgs),
    /// Check a node's source as the app does, or write the node author's guide.
    Node(node::NodeArgs),
}

fn main() -> ExitCode {
    match Cli::parse().command {
        None => {
            // No command: the usage, as `--help` prints it.
            println!("{}", Cli::command().render_help());
            ExitCode::SUCCESS
        }
        Some(Command::Profile(args)) => profile::main(args),
        Some(Command::Node(args)) => node::main(args),
    }
}
