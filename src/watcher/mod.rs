use std::path::Path;
use std::time::Duration;

use anyhow::Result;

use crate::queue::inbox::InboxFile;
use crate::queue::task::TaskFile;
use crate::tmux;

/// Events emitted by the state watcher.
#[derive(Debug, Clone, PartialEq)]
pub enum WatcherEvent {
    /// A task was assigned to an agent.
    TaskAssigned {
        agent: String,
        task_id: String,
    },
    /// An agent completed and wrote a report.
    ReportReceived {
        agent: String,
    },
    /// A state transition occurred.
    StateTransition {
        from: String,
        to: String,
    },
    /// An invalid transition was attempted.
    InvalidTransition {
        from: String,
        to: String,
        valid: Vec<String>,
    },
    /// An agent timed out.
    Timeout {
        state: String,
        elapsed_secs: u64,
        limit_secs: u64,
    },
}

/// Maps task filenames to agent names.
fn task_file_to_agent(filename: &str) -> Option<&str> {
    match filename {
        "planner.yaml" => Some("planner"),
        "builder.yaml" => Some("builder"),
        "checker.yaml" => Some("checker"),
        "writer.yaml" => Some("writer"),
        _ => None,
    }
}

/// Maps report filenames to the agent that wrote them.
fn report_file_to_agent(filename: &str) -> Option<&str> {
    match filename {
        "planner_report.yaml" => Some("planner"),
        "builder_report.yaml" => Some("builder"),
        "checker_report.yaml" => Some("checker"),
        "writer_report.yaml" => Some("writer"),
        _ => None,
    }
}

/// Determine the state trigger from a task assignment.
fn task_to_trigger(agent: &str) -> &str {
    match agent {
        "planner" => "task_received",
        "builder" => "plan_approved",
        "checker" => "builder_report_done",
        "writer" => "pr_created",
        _ => "unknown",
    }
}

/// Determine the state trigger from a report.
fn report_to_trigger(agent: &str) -> &str {
    match agent {
        "planner" => "planner_report_done",
        "builder" => "builder_report_done",
        "checker" => "checker_approved", // simplified; real logic checks verdict
        "writer" => "writer_report_done",
        _ => "unknown",
    }
}

/// Process a file change event and return watcher events.
pub fn process_file_event(
    filepath: &Path,
    queue_dir: &Path,
) -> Vec<WatcherEvent> {
    let mut events = Vec::new();

    let filename = match filepath.file_name().and_then(|f| f.to_str()) {
        Some(f) => f.to_string(),
        None => return events,
    };

    // Ignore non-YAML and lock files
    if !filename.ends_with(".yaml") || filename.contains(".lock") {
        return events;
    }

    let parent = filepath
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|f| f.to_str())
        .unwrap_or("");

    match parent {
        "tasks" => {
            if let Some(agent) = task_file_to_agent(&filename) {
                // Check if status is "assigned"
                if let Ok(task_file) = TaskFile::load(filepath) {
                    if task_file.task.status == crate::queue::task::TaskStatus::Assigned {
                        events.push(WatcherEvent::TaskAssigned {
                            agent: agent.to_string(),
                            task_id: task_file.task.task_id.clone(),
                        });
                    }
                }
            }
        }
        "reports" => {
            if let Some(agent) = report_file_to_agent(&filename) {
                events.push(WatcherEvent::ReportReceived {
                    agent: agent.to_string(),
                });
            }
        }
        _ => {}
    }

    events
}

/// Notify an agent by writing to their inbox and sending a tmux nudge.
pub fn notify_agent(
    agent: &str,
    message: &str,
    queue_dir: &Path,
    pane_target: &str,
) -> Result<()> {
    // Write inbox message
    let inbox_path = queue_dir.join("inbox").join(format!("{agent}.yaml"));
    let mut inbox = if inbox_path.exists() {
        InboxFile::load(&inbox_path).unwrap_or_else(|_| InboxFile::empty())
    } else {
        InboxFile::empty()
    };
    inbox.add_message("state_watcher", "task_assigned", message);
    inbox.save(&inbox_path)?;

    // Send tmux nudge (best effort, retry 3 times)
    for attempt in 1..=3 {
        match tmux::send_keys(pane_target, "inbox1") {
            Ok(true) => return Ok(()),
            Ok(false) | Err(_) => {
                if attempt < 3 {
                    std::thread::sleep(Duration::from_secs(3));
                }
            }
        }
    }

    Ok(()) // Best effort — inbox message is persisted even if nudge fails
}

/// Agent pane mapping.
pub fn agent_pane_target(agent: &str) -> &str {
    match agent {
        "lead" => "orchestra:main",
        "planner" => "orchestra-agents:agents.0",
        "builder" => "orchestra-agents:agents.1",
        "checker" => "orchestra-agents:agents.2",
        "writer" => "orchestra-agents:agents.3",
        _ => "orchestra:main",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::task::{TaskFile, TaskStatus};

    #[test]
    fn test_task_file_to_agent() {
        assert_eq!(task_file_to_agent("builder.yaml"), Some("builder"));
        assert_eq!(task_file_to_agent("planner.yaml"), Some("planner"));
        assert_eq!(task_file_to_agent("checker.yaml"), Some("checker"));
        assert_eq!(task_file_to_agent("writer.yaml"), Some("writer"));
        assert_eq!(task_file_to_agent("unknown.yaml"), None);
    }

    #[test]
    fn test_report_file_to_agent() {
        assert_eq!(report_file_to_agent("builder_report.yaml"), Some("builder"));
        assert_eq!(report_file_to_agent("planner_report.yaml"), Some("planner"));
        assert_eq!(report_file_to_agent("random.yaml"), None);
    }

    #[test]
    fn test_process_task_assigned() {
        let dir = tempfile::tempdir().unwrap();
        let tasks_dir = dir.path().join("tasks");
        std::fs::create_dir_all(&tasks_dir).unwrap();

        let task = TaskFile::new("build_001", "Implement feature", vec![]);
        let path = tasks_dir.join("builder.yaml");
        task.save(&path).unwrap();

        let events = process_file_event(&path, dir.path());
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0],
            WatcherEvent::TaskAssigned {
                agent: "builder".to_string(),
                task_id: "build_001".to_string(),
            }
        );
    }

    #[test]
    fn test_process_task_not_assigned() {
        let dir = tempfile::tempdir().unwrap();
        let tasks_dir = dir.path().join("tasks");
        std::fs::create_dir_all(&tasks_dir).unwrap();

        let mut task = TaskFile::new("build_001", "Done", vec![]);
        task.task.status = TaskStatus::Done;
        let path = tasks_dir.join("builder.yaml");
        task.save(&path).unwrap();

        let events = process_file_event(&path, dir.path());
        assert!(events.is_empty()); // Not assigned, no event
    }

    #[test]
    fn test_process_report() {
        let dir = tempfile::tempdir().unwrap();
        let reports_dir = dir.path().join("reports");
        std::fs::create_dir_all(&reports_dir).unwrap();

        let path = reports_dir.join("builder_report.yaml");
        std::fs::write(&path, "worker_id: builder\ntask_id: b1\nstatus: done\ntimestamp: now\n").unwrap();

        let events = process_file_event(&path, dir.path());
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0],
            WatcherEvent::ReportReceived {
                agent: "builder".to_string(),
            }
        );
    }

    #[test]
    fn test_ignore_lock_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tasks").join("builder.yaml.lock");
        let events = process_file_event(&path, dir.path());
        assert!(events.is_empty());
    }

    #[test]
    fn test_ignore_non_yaml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tasks").join("builder.txt");
        let events = process_file_event(&path, dir.path());
        assert!(events.is_empty());
    }

    #[test]
    fn test_agent_pane_targets() {
        assert_eq!(agent_pane_target("lead"), "orchestra:main");
        assert_eq!(agent_pane_target("planner"), "orchestra-agents:agents.0");
        assert_eq!(agent_pane_target("builder"), "orchestra-agents:agents.1");
        assert_eq!(agent_pane_target("checker"), "orchestra-agents:agents.2");
        assert_eq!(agent_pane_target("writer"), "orchestra-agents:agents.3");
    }

    #[test]
    fn test_notify_writes_inbox() {
        let dir = tempfile::tempdir().unwrap();
        let inbox_dir = dir.path().join("inbox");
        std::fs::create_dir_all(&inbox_dir).unwrap();

        // notify_agent will fail on tmux send_keys (no tmux), but inbox should be written
        let _ = notify_agent("builder", "Start working", dir.path(), "fake:pane");

        let inbox_path = inbox_dir.join("builder.yaml");
        assert!(inbox_path.exists());
        let inbox = InboxFile::load(&inbox_path).unwrap();
        assert_eq!(inbox.unread_count(), 1);
        assert_eq!(inbox.messages[0].content, "Start working");
    }
}
