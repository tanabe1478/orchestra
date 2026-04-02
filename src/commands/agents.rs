use crate::tmux::AgentConfig;

/// All agents in the orchestra system.
pub const AGENT_IDS: &[&str] = &["lead", "planner", "builder", "checker", "writer"];

/// Agents that run in the agents session (not lead).
pub const PANE_AGENT_IDS: &[&str] = &["planner", "builder", "checker", "writer"];

/// Session names.
pub const SESSION_LEAD: &str = "orchestra";
pub const SESSION_AGENTS: &str = "orchestra-agents";

/// Build the startup prompt for an agent.
pub fn startup_prompt(agent_id: &str) -> String {
    if agent_id == "lead" {
        format!(
            "MANDATORY FIRST ACTION: You MUST execute these steps before doing ANYTHING else. \
             Step 1: Run tmux display-message -t \"$TMUX_PANE\" -p '#{{@agent_id}}' to identify yourself. \
             Step 2: Read instructions/lead.md completely. \
             Step 3: Read queue/inbox/lead.yaml. \
             Step 4: Report ready and wait for user instructions. \
             When the user gives you a task, invoke /orchestra skill to execute the pipeline. \
             NEVER implement code yourself."
        )
    } else {
        format!(
            "MANDATORY FIRST ACTION: You MUST execute these steps before doing ANYTHING else. \
             Step 1: Run tmux display-message -t \"$TMUX_PANE\" -p '#{{@agent_id}}' to identify yourself. \
             Step 2: Read instructions/{agent_id}.md completely. \
             Step 3: Read queue/inbox/{agent_id}.yaml. \
             Step 4: Report ready and wait for task assignment via inbox."
        )
    }
}

/// Build agent configurations for all agents.
pub fn build_agent_configs(model: &str) -> Vec<AgentConfig> {
    vec![
        AgentConfig {
            id: "lead".to_string(),
            model: model.to_string(),
            permission_mode: "default".to_string(),
            pane_target: format!("{SESSION_LEAD}:main"),
        },
        AgentConfig {
            id: "planner".to_string(),
            model: model.to_string(),
            permission_mode: "default".to_string(),
            pane_target: format!("{SESSION_AGENTS}:agents.0"),
        },
        AgentConfig {
            id: "builder".to_string(),
            model: model.to_string(),
            permission_mode: "dangerously-skip-permissions".to_string(),
            pane_target: format!("{SESSION_AGENTS}:agents.1"),
        },
        AgentConfig {
            id: "checker".to_string(),
            model: "sonnet".to_string(),
            permission_mode: "dangerously-skip-permissions".to_string(),
            pane_target: format!("{SESSION_AGENTS}:agents.2"),
        },
        AgentConfig {
            id: "writer".to_string(),
            model: "sonnet".to_string(),
            permission_mode: "dangerously-skip-permissions".to_string(),
            pane_target: format!("{SESSION_AGENTS}:agents.3"),
        },
    ]
}

/// Get the pane index for a pane agent (0-based).
pub fn pane_index(agent_id: &str) -> Option<usize> {
    PANE_AGENT_IDS.iter().position(|&id| id == agent_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_ids() {
        assert_eq!(AGENT_IDS.len(), 5);
        assert_eq!(PANE_AGENT_IDS.len(), 4);
        assert!(!PANE_AGENT_IDS.contains(&"lead"));
    }

    #[test]
    fn test_build_agent_configs() {
        let configs = build_agent_configs("opus");
        assert_eq!(configs.len(), 5);
        assert_eq!(configs[0].id, "lead");
        assert_eq!(configs[0].permission_mode, "default");
        assert_eq!(configs[1].id, "planner");
        assert_eq!(configs[2].id, "builder");
        assert_eq!(configs[2].permission_mode, "dangerously-skip-permissions");
        assert_eq!(configs[3].model, "sonnet"); // checker
        assert_eq!(configs[4].model, "sonnet"); // writer
    }

    #[test]
    fn test_startup_prompt_lead() {
        let prompt = startup_prompt("lead");
        assert!(prompt.contains("instructions/lead.md"));
        assert!(prompt.contains("/orchestra skill"));
        assert!(prompt.contains("NEVER implement code"));
    }

    #[test]
    fn test_startup_prompt_builder() {
        let prompt = startup_prompt("builder");
        assert!(prompt.contains("instructions/builder.md"));
        assert!(prompt.contains("inbox/builder.yaml"));
        assert!(!prompt.contains("/orchestra skill"));
    }

    #[test]
    fn test_pane_index() {
        assert_eq!(pane_index("planner"), Some(0));
        assert_eq!(pane_index("builder"), Some(1));
        assert_eq!(pane_index("checker"), Some(2));
        assert_eq!(pane_index("writer"), Some(3));
        assert_eq!(pane_index("lead"), None);
    }

    #[test]
    fn test_session_names() {
        assert_eq!(SESSION_LEAD, "orchestra");
        assert_eq!(SESSION_AGENTS, "orchestra-agents");
    }
}
