use std::process::Command;

use anyhow::{bail, Context, Result};

/// Agent configuration for tmux pane setup.
#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub id: String,
    pub model: String,
    pub permission_mode: String, // "default", "plan", "dangerously-skip-permissions"
    pub pane_target: String,     // e.g., "orchestra-agents:agents.0"
}

/// Result of a tmux command execution.
#[derive(Debug)]
pub struct TmuxResult {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Execute a tmux command and return the result.
pub fn tmux_cmd(args: &[&str]) -> Result<TmuxResult> {
    let output = Command::new("tmux")
        .args(args)
        .output()
        .context("failed to execute tmux")?;

    Ok(TmuxResult {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).trim().to_string(),
        stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
    })
}

/// Check if a tmux session exists.
pub fn session_exists(session_name: &str) -> bool {
    tmux_cmd(&["has-session", "-t", session_name])
        .map(|r| r.success)
        .unwrap_or(false)
}

/// Kill a tmux session.
pub fn kill_session(session_name: &str) -> Result<bool> {
    let result = tmux_cmd(&["kill-session", "-t", session_name])?;
    Ok(result.success)
}

/// Send keys to a tmux pane.
pub fn send_keys(pane_target: &str, keys: &str) -> Result<bool> {
    let result = tmux_cmd(&["send-keys", "-t", pane_target, keys, "Enter"])?;
    Ok(result.success)
}

/// Capture pane output (last N lines).
pub fn capture_pane(pane_target: &str, lines: u32) -> Result<String> {
    let start = format!("-{lines}");
    let result = tmux_cmd(&["capture-pane", "-t", pane_target, "-p", "-S", &start])?;
    if result.success {
        Ok(result.stdout)
    } else {
        bail!("capture-pane failed: {}", result.stderr)
    }
}

/// Get a tmux pane option value (e.g., @agent_id).
pub fn get_pane_option(pane_target: &str, option: &str) -> Result<String> {
    let result = tmux_cmd(&[
        "show-options", "-p", "-t", pane_target, "-v", option,
    ])?;
    Ok(result.stdout)
}

/// Set a tmux pane option value.
pub fn set_pane_option(pane_target: &str, option: &str, value: &str) -> Result<()> {
    tmux_cmd(&[
        "set-option", "-p", "-t", pane_target, option, value,
    ])?;
    Ok(())
}

/// Build the Claude Code launch command for an agent.
pub fn build_claude_command(agent: &AgentConfig, session_id: &str, add_dir: Option<&str>, startup_prompt: &str) -> String {
    let mut cmd = format!("claude --model '{}' --effort max", agent.model);

    match agent.permission_mode.as_str() {
        "dangerously-skip-permissions" => {
            cmd.push_str(" --dangerously-skip-permissions");
        }
        mode => {
            cmd.push_str(&format!(" --permission-mode '{mode}'"));
        }
    }

    cmd.push_str(&format!(" --session-id '{session_id}'"));

    if let Some(dir) = add_dir {
        cmd.push_str(&format!(" --add-dir '{dir}'"));
    }

    cmd.push_str(&format!(" \"{startup_prompt}\""));
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_claude_command_with_skip_permissions() {
        let agent = AgentConfig {
            id: "builder".to_string(),
            model: "opus".to_string(),
            permission_mode: "dangerously-skip-permissions".to_string(),
            pane_target: "orchestra-agents:agents.1".to_string(),
        };

        let cmd = build_claude_command(&agent, "uuid-123", Some("/path/to/repo"), "Start");
        assert!(cmd.contains("--model 'opus'"));
        assert!(cmd.contains("--dangerously-skip-permissions"));
        assert!(cmd.contains("--session-id 'uuid-123'"));
        assert!(cmd.contains("--add-dir '/path/to/repo'"));
        assert!(cmd.contains("\"Start\""));
    }

    #[test]
    fn test_build_claude_command_with_plan_mode() {
        let agent = AgentConfig {
            id: "planner".to_string(),
            model: "opus".to_string(),
            permission_mode: "default".to_string(),
            pane_target: "orchestra-agents:agents.0".to_string(),
        };

        let cmd = build_claude_command(&agent, "uuid-456", None, "Plan");
        assert!(cmd.contains("--permission-mode 'default'"));
        assert!(!cmd.contains("--add-dir"));
    }

    #[test]
    fn test_build_claude_command_no_add_dir() {
        let agent = AgentConfig {
            id: "lead".to_string(),
            model: "opus".to_string(),
            permission_mode: "default".to_string(),
            pane_target: "orchestra:main".to_string(),
        };

        let cmd = build_claude_command(&agent, "uuid-789", None, "Hello");
        assert!(!cmd.contains("--add-dir"));
    }
}
