mod cli;
mod commands;
mod pipeline;
mod queue;
mod tmux;
mod watcher;

use std::path::PathBuf;

use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    let cli = cli::Cli::parse();

    // Resolve orchestra root directory (where this binary lives)
    let orchestra_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));

    // Use current dir as fallback for development
    let orchestra_dir = if orchestra_dir.join("CLAUDE.md").exists()
        || orchestra_dir.join("Cargo.toml").exists()
    {
        orchestra_dir
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    };

    match cli.command {
        cli::Command::Start { target_repo, model } => {
            let target = if target_repo == PathBuf::from(".") {
                None
            } else {
                let resolved = std::fs::canonicalize(&target_repo)?;
                Some(resolved)
            };
            commands::start::run_start(
                &orchestra_dir,
                target.as_deref(),
                &model,
            )?;
        }
        cli::Command::Stop => {
            println!("Stopping orchestra...");
            // Save logs
            let session_id = commands::snapshot::generate_session_id();
            let log_dir = commands::snapshot::create_log_dir(&orchestra_dir, &session_id)?;
            let entry = commands::snapshot::session_entry(&session_id, "stop");
            commands::snapshot::append_jsonl(&log_dir, &entry)?;

            // Copy queue state
            commands::snapshot::copy_queue_state(
                &orchestra_dir.join("queue"),
                &log_dir,
            )?;

            println!("  Logs saved to {}", log_dir.display());

            // Kill watchers and sessions
            let _ = std::process::Command::new("pkill").args(["-f", "state_watcher"]).status();
            let _ = std::process::Command::new("pkill").args(["-f", "inbox_watcher"]).status();
            let _ = tmux::kill_session(commands::agents::SESSION_LEAD);
            let _ = tmux::kill_session(commands::agents::SESSION_AGENTS);

            println!("  All sessions stopped.");
        }
        cli::Command::Status => {
            let state_file = orchestra_dir.join("queue/state.yaml");
            if state_file.exists() {
                let content = std::fs::read_to_string(&state_file)?;
                println!("Pipeline State:\n{content}");
            } else {
                println!("No pipeline state (not started).");
            }

            // Check tmux sessions
            if tmux::session_exists(commands::agents::SESSION_LEAD) {
                println!("Lead session: RUNNING");
            } else {
                println!("Lead session: STOPPED");
            }
            if tmux::session_exists(commands::agents::SESSION_AGENTS) {
                println!("Agents session: RUNNING");
            } else {
                println!("Agents session: STOPPED");
            }
        }
        cli::Command::Snapshot => {
            let session_id = commands::snapshot::generate_session_id();
            let log_dir = commands::snapshot::create_log_dir(&orchestra_dir, &session_id)?;

            let entry = commands::snapshot::session_entry(&session_id, "snapshot");
            commands::snapshot::append_jsonl(&log_dir, &entry)?;

            // Capture transcripts
            for (agent, pane) in [
                ("lead", "orchestra:main"),
                ("planner", "orchestra-agents:agents.0"),
                ("builder", "orchestra-agents:agents.1"),
                ("checker", "orchestra-agents:agents.2"),
                ("writer", "orchestra-agents:agents.3"),
            ] {
                if let Ok(output) = tmux::capture_pane(pane, 5000) {
                    if let Ok(lines) = commands::snapshot::save_transcript(&log_dir, agent, &output) {
                        let model = if agent == "checker" || agent == "writer" { "sonnet" } else { "opus" };
                        let entry = commands::snapshot::transcript_entry(
                            &session_id, agent, model,
                            &format!("{agent}.transcript.txt"), lines,
                        );
                        commands::snapshot::append_jsonl(&log_dir, &entry)?;
                    }
                }
            }

            // Copy queue
            commands::snapshot::copy_queue_state(
                &orchestra_dir.join("queue"),
                &log_dir,
            )?;

            println!("Snapshot saved: {}", log_dir.display());
        }
    }

    Ok(())
}
