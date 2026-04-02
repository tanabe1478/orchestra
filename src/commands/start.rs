use std::path::Path;
use std::process::Command;

use anyhow::{bail, Context, Result};

use super::agents::*;
use crate::queue::inbox::InboxFile;
use crate::tmux;

/// Initialize the queue directory structure.
pub fn init_queue(base_dir: &Path) -> Result<()> {
    let queue_dir = base_dir.join("queue");

    // Reset queue (previous session state must not leak)
    if queue_dir.exists() {
        std::fs::remove_dir_all(&queue_dir)
            .context("failed to remove old queue")?;
    }

    std::fs::create_dir_all(queue_dir.join("inbox"))?;
    std::fs::create_dir_all(queue_dir.join("tasks"))?;
    std::fs::create_dir_all(queue_dir.join("reports"))?;

    // Create empty inbox files
    for agent in AGENT_IDS {
        let inbox = InboxFile::empty();
        inbox.save(&queue_dir.join("inbox").join(format!("{agent}.yaml")))?;
    }

    Ok(())
}

/// Initialize the pipeline state directory.
pub fn init_pipeline_state(base_dir: &Path) -> Result<()> {
    let state_dir = base_dir.join(".orchestra");
    if state_dir.exists() {
        std::fs::remove_dir_all(&state_dir)?;
    }
    std::fs::create_dir_all(&state_dir)?;
    Ok(())
}

/// Ensure Python venv exists with pyyaml (for legacy inbox_write.sh compatibility).
pub fn ensure_venv(base_dir: &Path) -> Result<()> {
    let venv_python = base_dir.join(".venv/bin/python3");
    if venv_python.exists() {
        // Check if yaml is importable
        let output = Command::new(&venv_python)
            .args(["-c", "import yaml"])
            .output()?;
        if output.status.success() {
            return Ok(());
        }
    }

    println!("  Setting up Python venv...");
    let status = Command::new("python3")
        .args(["-m", "venv", &base_dir.join(".venv").to_string_lossy()])
        .status()
        .context("python3 -m venv failed")?;
    if !status.success() {
        bail!("failed to create venv");
    }

    let pip = base_dir.join(".venv/bin/pip");
    let status = Command::new(&pip)
        .args(["install", "-q", "pyyaml"])
        .status()
        .context("pip install pyyaml failed")?;
    if !status.success() {
        bail!("failed to install pyyaml");
    }

    Ok(())
}

/// Run the full start sequence.
pub fn run_start(orchestra_dir: &Path, target_repo: Option<&Path>, model: &str) -> Result<()> {
    // Prerequisites
    for cmd in ["tmux", "claude", "gh", "fswatch"] {
        if Command::new("which").arg(cmd).output()?.status.success() {
            continue;
        }
        bail!("{cmd} not found. Please install it first.");
    }

    // Kill existing sessions
    println!("\n  Cleaning up...");
    let _ = tmux::kill_session(SESSION_LEAD);
    let _ = tmux::kill_session(SESSION_AGENTS);

    // Kill existing watchers
    let _ = Command::new("pkill").args(["-f", "state_watcher"]).status();
    let _ = Command::new("pkill").args(["-f", "inbox_watcher"]).status();

    // Init directories
    println!("  Initializing workspace...");
    init_queue(orchestra_dir)?;
    init_pipeline_state(orchestra_dir)?;
    std::fs::create_dir_all(orchestra_dir.join("logs"))?;
    ensure_venv(orchestra_dir)?;

    // Create lead session
    println!("  Creating lead session...");
    tmux::tmux_cmd(&[
        "new-session", "-d", "-s", SESSION_LEAD, "-n", "main",
        "-c", &orchestra_dir.to_string_lossy(),
    ])?;

    // Set pane border style
    for opt in [
        &["set-option", "-t", SESSION_LEAD, "pane-border-status", "top"],
        &["set-option", "-t", SESSION_LEAD, "pane-border-format",
          "#{?pane_active,#[reverse],}#[bold]#{@agent_id}#[default] (#{@model_name}) #{@current_task}"],
    ] {
        let _ = tmux::tmux_cmd(opt.as_slice());
    }

    // Set lead identity
    let _ = tmux::set_pane_option(&format!("{SESSION_LEAD}:main"), "@agent_id", "lead");
    let _ = tmux::set_pane_option(&format!("{SESSION_LEAD}:main"), "@model_name", model);
    let _ = tmux::set_pane_option(&format!("{SESSION_LEAD}:main"), "@current_task", "ready");

    // Create agents session (2x2 grid)
    println!("  Creating agents session...");
    tmux::tmux_cmd(&[
        "new-session", "-d", "-s", SESSION_AGENTS, "-n", "agents",
        "-c", &orchestra_dir.to_string_lossy(),
    ])?;

    // Split into 2x2
    tmux::tmux_cmd(&["split-window", "-h", "-t", &format!("{SESSION_AGENTS}:agents")])?;
    tmux::tmux_cmd(&["split-window", "-v", "-t", &format!("{SESSION_AGENTS}:agents.0")])?;
    tmux::tmux_cmd(&["split-window", "-v", "-t", &format!("{SESSION_AGENTS}:agents.2")])?;

    // Set pane border for agents
    for opt in [
        &["set-option", "-t", SESSION_AGENTS, "-w", "pane-border-status", "top"],
        &["set-option", "-t", SESSION_AGENTS, "-w", "pane-border-format",
          "#{?pane_active,#[reverse],}#[bold]#{@agent_id}#[default] (#{@model_name}) #{@current_task}"],
    ] {
        let _ = tmux::tmux_cmd(opt.as_slice());
    }

    // Configure and launch agents
    let configs = build_agent_configs(model);
    let add_dir = target_repo.map(|p| p.to_string_lossy().to_string());

    for config in &configs {
        let session_id = uuid::Uuid::new_v4().to_string();
        let prompt = startup_prompt(&config.id);
        let claude_cmd = tmux::build_claude_command(
            config,
            &session_id,
            add_dir.as_deref(),
            &prompt,
        );

        // Set pane identity
        let _ = tmux::set_pane_option(&config.pane_target, "@agent_id", &config.id);
        let _ = tmux::set_pane_option(&config.pane_target, "@model_name", &config.model);
        let _ = tmux::set_pane_option(&config.pane_target, "@current_task", "standby");

        // Launch Claude
        let _ = tmux::send_keys(&config.pane_target, &claude_cmd);
        println!("  {} ({}) launched", config.id, config.model);

        std::thread::sleep(std::time::Duration::from_secs(1));
    }

    // Start state watcher
    // TODO: Replace shell script with Rust watcher thread
    let watcher_script = orchestra_dir.join("scripts/state_watcher.sh");
    if watcher_script.exists() {
        let log_path = orchestra_dir.join("logs/state_watcher.log");
        let _ = Command::new("bash")
            .arg(&watcher_script)
            .stdout(std::fs::File::create(&log_path).unwrap_or_else(|_| {
                std::fs::File::create("/dev/null").unwrap()
            }))
            .stderr(std::process::Stdio::null())
            .spawn();
        println!("  State watcher started");
    }

    println!("\n  Ready!");
    println!("  Lead:   tmux attach -t {SESSION_LEAD}       (alias: css)");
    println!("  Agents: tmux attach -t {SESSION_AGENTS}  (alias: csm)\n");

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_init_queue() {
        let tmp = tempfile::tempdir().unwrap();
        init_queue(tmp.path()).unwrap();

        assert!(tmp.path().join("queue/inbox").exists());
        assert!(tmp.path().join("queue/tasks").exists());
        assert!(tmp.path().join("queue/reports").exists());

        // All agents should have inbox files
        for agent in AGENT_IDS {
            let inbox_path = tmp.path().join(format!("queue/inbox/{agent}.yaml"));
            assert!(inbox_path.exists(), "missing inbox for {agent}");
            let inbox = InboxFile::load(&inbox_path).unwrap();
            assert_eq!(inbox.messages.len(), 0);
        }
    }

    #[test]
    fn test_init_queue_resets_existing() {
        let tmp = tempfile::tempdir().unwrap();

        // Create old data
        let old_task = tmp.path().join("queue/tasks/builder.yaml");
        std::fs::create_dir_all(old_task.parent().unwrap()).unwrap();
        std::fs::write(&old_task, "old data").unwrap();

        init_queue(tmp.path()).unwrap();

        // Old data should be gone
        assert!(!std::fs::read_to_string(tmp.path().join("queue/tasks/builder.yaml"))
            .unwrap_or_default()
            .contains("old data"));
    }

    #[test]
    fn test_init_pipeline_state() {
        let tmp = tempfile::tempdir().unwrap();
        init_pipeline_state(tmp.path()).unwrap();
        assert!(tmp.path().join(".orchestra").exists());
    }

    #[test]
    fn test_init_pipeline_state_resets() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join(".orchestra/old.yaml");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "old").unwrap();

        init_pipeline_state(tmp.path()).unwrap();
        assert!(!old.exists());
    }
}
