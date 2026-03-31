use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Multi-agent orchestration system for Claude Code.
#[derive(Parser, Debug)]
#[command(name = "orchestra", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Start all agents (tmux sessions + Claude Code).
    Start {
        /// Target repository path (added via --add-dir).
        #[arg(default_value = ".")]
        target_repo: PathBuf,

        /// Model override for lead agent.
        #[arg(long, default_value = "opus")]
        model: String,
    },

    /// Stop all sessions and save logs.
    Stop,

    /// Show agent and pipeline status.
    Status,

    /// Save logs without stopping (on-demand snapshot).
    Snapshot,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn test_parse_start() {
        let cli = Cli::parse_from(["orchestra", "start", "/path/to/repo"]);
        match cli.command {
            Command::Start { target_repo, model } => {
                assert_eq!(target_repo, PathBuf::from("/path/to/repo"));
                assert_eq!(model, "opus");
            }
            _ => panic!("expected Start"),
        }
    }

    #[test]
    fn test_parse_start_default() {
        let cli = Cli::parse_from(["orchestra", "start"]);
        match cli.command {
            Command::Start { target_repo, .. } => {
                assert_eq!(target_repo, PathBuf::from("."));
            }
            _ => panic!("expected Start"),
        }
    }

    #[test]
    fn test_parse_start_with_model() {
        let cli = Cli::parse_from(["orchestra", "start", ".", "--model", "sonnet"]);
        match cli.command {
            Command::Start { model, .. } => {
                assert_eq!(model, "sonnet");
            }
            _ => panic!("expected Start"),
        }
    }

    #[test]
    fn test_parse_stop() {
        let cli = Cli::parse_from(["orchestra", "stop"]);
        assert!(matches!(cli.command, Command::Stop));
    }

    #[test]
    fn test_parse_status() {
        let cli = Cli::parse_from(["orchestra", "status"]);
        assert!(matches!(cli.command, Command::Status));
    }

    #[test]
    fn test_parse_snapshot() {
        let cli = Cli::parse_from(["orchestra", "snapshot"]);
        assert!(matches!(cli.command, Command::Snapshot));
    }
}
