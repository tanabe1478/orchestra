use std::collections::HashMap;
use std::path::Path;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// A pipeline definition loaded from YAML.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PipelineDefinition {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    pub initial_state: String,
    pub states: Vec<StateDefinition>,
}

/// A single state in the pipeline.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StateDefinition {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub timeout_seconds: u64,
    #[serde(default)]
    pub transitions: Vec<TransitionDefinition>,
}

/// A valid transition from one state to another.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TransitionDefinition {
    pub to: String,
    pub trigger: String,
    #[serde(default)]
    pub requires_user_approval: bool,
    #[serde(default)]
    pub condition: Option<String>,
}

/// The current runtime state of the pipeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineState {
    pub current_state: String,
    pub previous_state: String,
    pub timestamp: DateTime<Utc>,
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub history: Vec<StateTransition>,
}

/// A recorded state transition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateTransition {
    pub from: String,
    pub to: String,
    pub trigger: String,
    pub timestamp: DateTime<Utc>,
}

/// Result of a transition attempt.
#[derive(Debug, PartialEq)]
pub enum TransitionResult {
    /// Transition succeeded.
    Ok { from: String, to: String, agent: Option<String> },
    /// Transition is invalid (not in the pipeline definition).
    Invalid { from: String, to: String, valid_targets: Vec<String> },
    /// Transition requires user approval.
    RequiresApproval { from: String, to: String, trigger: String },
}

/// The state machine that enforces pipeline transitions.
pub struct StateMachine {
    definition: PipelineDefinition,
    state: PipelineState,
    /// Pre-computed map: state_name → StateDefinition
    state_map: HashMap<String, StateDefinition>,
}

impl StateMachine {
    /// Create a new state machine from a pipeline definition.
    pub fn new(definition: PipelineDefinition) -> Self {
        let state_map: HashMap<String, StateDefinition> = definition
            .states
            .iter()
            .map(|s| (s.name.clone(), s.clone()))
            .collect();

        let initial = definition.initial_state.clone();
        let state = PipelineState {
            current_state: initial.clone(),
            previous_state: String::new(),
            timestamp: Utc::now(),
            task_id: None,
            agent: None,
            history: Vec::new(),
        };

        Self { definition, state, state_map }
    }

    /// Load a pipeline definition from a YAML file.
    pub fn from_yaml(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read pipeline file: {}", path.display()))?;
        let definition: PipelineDefinition = serde_yaml::from_str(&content)
            .with_context(|| "failed to parse pipeline YAML")?;
        Ok(Self::new(definition))
    }

    /// Get the current state name.
    pub fn current_state(&self) -> &str {
        &self.state.current_state
    }

    /// Get the full pipeline state (for serialization).
    pub fn state(&self) -> &PipelineState {
        &self.state
    }

    /// Get valid transition targets from the current state.
    pub fn valid_transitions(&self) -> Vec<&TransitionDefinition> {
        self.state_map
            .get(&self.state.current_state)
            .map(|s| s.transitions.iter().collect())
            .unwrap_or_default()
    }

    /// Attempt to transition to a new state via a trigger.
    pub fn transition(&mut self, trigger: &str) -> TransitionResult {
        let current = self.state.current_state.clone();

        let Some(state_def) = self.state_map.get(&current) else {
            return TransitionResult::Invalid {
                from: current,
                to: String::new(),
                valid_targets: vec![],
            };
        };

        // Find matching transition
        let Some(transition) = state_def
            .transitions
            .iter()
            .find(|t| t.trigger == trigger)
        else {
            let valid = state_def.transitions.iter().map(|t| t.to.clone()).collect();
            return TransitionResult::Invalid {
                from: current,
                to: format!("(trigger: {trigger})"),
                valid_targets: valid,
            };
        };

        // Check if user approval is required
        if transition.requires_user_approval {
            return TransitionResult::RequiresApproval {
                from: current,
                to: transition.to.clone(),
                trigger: trigger.to_string(),
            };
        }

        // Execute transition
        let to = transition.to.clone();
        let agent = self.state_map.get(&to).and_then(|s| s.agent.clone());

        self.state.history.push(StateTransition {
            from: current.clone(),
            to: to.clone(),
            trigger: trigger.to_string(),
            timestamp: Utc::now(),
        });

        self.state.previous_state = current.clone();
        self.state.current_state = to.clone();
        self.state.timestamp = Utc::now();
        self.state.agent = agent.clone();

        TransitionResult::Ok { from: current, to, agent }
    }

    /// Force a transition (bypass validation, for approved transitions).
    pub fn force_transition(&mut self, to: &str) -> Result<()> {
        if !self.state_map.contains_key(to) {
            bail!("unknown state: {to}");
        }

        let from = self.state.current_state.clone();
        let agent = self.state_map.get(to).and_then(|s| s.agent.clone());

        self.state.history.push(StateTransition {
            from: from.clone(),
            to: to.to_string(),
            trigger: "forced".to_string(),
            timestamp: Utc::now(),
        });

        self.state.previous_state = from;
        self.state.current_state = to.to_string();
        self.state.timestamp = Utc::now();
        self.state.agent = agent;

        Ok(())
    }

    /// Check if the current state has timed out.
    pub fn check_timeout(&self) -> Option<(String, u64, u64)> {
        let state_def = self.state_map.get(&self.state.current_state)?;
        let timeout = state_def.timeout_seconds;
        if timeout == 0 {
            return None;
        }

        let elapsed = Utc::now()
            .signed_duration_since(self.state.timestamp)
            .num_seconds() as u64;

        if elapsed > timeout {
            Some((self.state.current_state.clone(), elapsed, timeout))
        } else {
            None
        }
    }

    /// Save the current state to a YAML file.
    pub fn save_state(&self, path: &Path) -> Result<()> {
        let content = serde_yaml::to_string(&self.state)
            .context("failed to serialize state")?;
        std::fs::write(path, content)
            .with_context(|| format!("failed to write state file: {}", path.display()))?;
        Ok(())
    }

    /// Load state from a YAML file.
    pub fn load_state(&mut self, path: &Path) -> Result<()> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read state file: {}", path.display()))?;
        self.state = serde_yaml::from_str(&content)
            .context("failed to parse state YAML")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_pipeline() -> PipelineDefinition {
        PipelineDefinition {
            name: "test".to_string(),
            version: "1.0".to_string(),
            description: "test pipeline".to_string(),
            initial_state: "idle".to_string(),
            states: vec![
                StateDefinition {
                    name: "idle".to_string(),
                    description: String::new(),
                    agent: None,
                    timeout_seconds: 0,
                    transitions: vec![
                        TransitionDefinition {
                            to: "planning".to_string(),
                            trigger: "task_received".to_string(),
                            requires_user_approval: false,
                            condition: None,
                        },
                        TransitionDefinition {
                            to: "building".to_string(),
                            trigger: "planner_skip_approved".to_string(),
                            requires_user_approval: true,
                            condition: None,
                        },
                    ],
                },
                StateDefinition {
                    name: "planning".to_string(),
                    description: String::new(),
                    agent: Some("planner".to_string()),
                    timeout_seconds: 600,
                    transitions: vec![TransitionDefinition {
                        to: "building".to_string(),
                        trigger: "planner_report_done".to_string(),
                        requires_user_approval: false,
                        condition: None,
                    }],
                },
                StateDefinition {
                    name: "building".to_string(),
                    description: String::new(),
                    agent: Some("builder".to_string()),
                    timeout_seconds: 1800,
                    transitions: vec![TransitionDefinition {
                        to: "reviewing".to_string(),
                        trigger: "builder_report_done".to_string(),
                        requires_user_approval: false,
                        condition: None,
                    }],
                },
                StateDefinition {
                    name: "reviewing".to_string(),
                    description: String::new(),
                    agent: Some("checker".to_string()),
                    timeout_seconds: 600,
                    transitions: vec![
                        TransitionDefinition {
                            to: "complete".to_string(),
                            trigger: "checker_approved".to_string(),
                            requires_user_approval: false,
                            condition: None,
                        },
                    ],
                },
                StateDefinition {
                    name: "complete".to_string(),
                    description: String::new(),
                    agent: None,
                    timeout_seconds: 0,
                    transitions: vec![],
                },
            ],
        }
    }

    #[test]
    fn test_initial_state() {
        let sm = StateMachine::new(test_pipeline());
        assert_eq!(sm.current_state(), "idle");
    }

    #[test]
    fn test_valid_transition() {
        let mut sm = StateMachine::new(test_pipeline());
        let result = sm.transition("task_received");
        assert_eq!(
            result,
            TransitionResult::Ok {
                from: "idle".to_string(),
                to: "planning".to_string(),
                agent: Some("planner".to_string()),
            }
        );
        assert_eq!(sm.current_state(), "planning");
    }

    #[test]
    fn test_invalid_transition_wrong_trigger() {
        let mut sm = StateMachine::new(test_pipeline());
        let result = sm.transition("builder_report_done");
        match result {
            TransitionResult::Invalid { from, valid_targets, .. } => {
                assert_eq!(from, "idle");
                assert!(valid_targets.contains(&"planning".to_string()));
                assert!(valid_targets.contains(&"building".to_string()));
            }
            _ => panic!("expected Invalid"),
        }
        assert_eq!(sm.current_state(), "idle"); // state unchanged
    }

    #[test]
    fn test_requires_user_approval() {
        let mut sm = StateMachine::new(test_pipeline());
        let result = sm.transition("planner_skip_approved");
        assert_eq!(
            result,
            TransitionResult::RequiresApproval {
                from: "idle".to_string(),
                to: "building".to_string(),
                trigger: "planner_skip_approved".to_string(),
            }
        );
        assert_eq!(sm.current_state(), "idle"); // state unchanged
    }

    #[test]
    fn test_force_transition_after_approval() {
        let mut sm = StateMachine::new(test_pipeline());
        // User approved the skip
        sm.force_transition("building").unwrap();
        assert_eq!(sm.current_state(), "building");
        assert_eq!(sm.state().agent, Some("builder".to_string()));
    }

    #[test]
    fn test_full_pipeline_flow() {
        let mut sm = StateMachine::new(test_pipeline());

        // idle → planning
        assert!(matches!(sm.transition("task_received"), TransitionResult::Ok { .. }));
        assert_eq!(sm.current_state(), "planning");

        // planning → building
        assert!(matches!(sm.transition("planner_report_done"), TransitionResult::Ok { .. }));
        assert_eq!(sm.current_state(), "building");

        // building → reviewing
        assert!(matches!(sm.transition("builder_report_done"), TransitionResult::Ok { .. }));
        assert_eq!(sm.current_state(), "reviewing");

        // reviewing → complete
        assert!(matches!(sm.transition("checker_approved"), TransitionResult::Ok { .. }));
        assert_eq!(sm.current_state(), "complete");

        // history should have 4 transitions
        assert_eq!(sm.state().history.len(), 4);
    }

    #[test]
    fn test_cannot_skip_review() {
        let mut sm = StateMachine::new(test_pipeline());
        sm.transition("task_received"); // → planning
        sm.transition("planner_report_done"); // → building

        // Try to skip directly to complete (invalid)
        let result = sm.transition("checker_approved");
        assert!(matches!(result, TransitionResult::Invalid { .. }));
        assert_eq!(sm.current_state(), "building"); // still building
    }

    #[test]
    fn test_save_and_load_state() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("state.yaml");

        let mut sm = StateMachine::new(test_pipeline());
        sm.transition("task_received");
        sm.save_state(&state_path).unwrap();

        let mut sm2 = StateMachine::new(test_pipeline());
        sm2.load_state(&state_path).unwrap();
        assert_eq!(sm2.current_state(), "planning");
        assert_eq!(sm2.state().history.len(), 1);
    }

    #[test]
    fn test_load_from_yaml() {
        let dir = tempfile::tempdir().unwrap();
        let yaml_path = dir.path().join("pipeline.yaml");
        let content = r#"
name: test
version: "1.0"
initial_state: idle
states:
  - name: idle
    transitions:
      - to: working
        trigger: start
  - name: working
    agent: builder
    timeout_seconds: 60
    transitions:
      - to: done
        trigger: finished
  - name: done
    transitions: []
"#;
        std::fs::write(&yaml_path, content).unwrap();

        let mut sm = StateMachine::from_yaml(&yaml_path).unwrap();
        assert_eq!(sm.current_state(), "idle");

        let result = sm.transition("start");
        assert!(matches!(result, TransitionResult::Ok { .. }));
        assert_eq!(sm.current_state(), "working");
    }

    #[test]
    fn test_valid_transitions_list() {
        let sm = StateMachine::new(test_pipeline());
        let transitions = sm.valid_transitions();
        assert_eq!(transitions.len(), 2);
        assert_eq!(transitions[0].to, "planning");
        assert_eq!(transitions[1].to, "building");
    }

    #[test]
    fn test_force_transition_unknown_state() {
        let mut sm = StateMachine::new(test_pipeline());
        let result = sm.force_transition("nonexistent");
        assert!(result.is_err());
    }
}
