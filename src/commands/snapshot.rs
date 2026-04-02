use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;
use serde_json::json;

use super::agents::AGENT_IDS;

/// Generate a session ID for log storage.
pub fn generate_session_id() -> String {
    let date = Utc::now().format("%Y-%m-%d");
    let uuid = &uuid::Uuid::new_v4().to_string()[..8];
    format!("{date}-{uuid}")
}

/// Create the log directory and return its path.
pub fn create_log_dir(base_dir: &Path, session_id: &str) -> Result<PathBuf> {
    let log_dir = base_dir.join("logs").join("sessions").join(session_id);
    std::fs::create_dir_all(&log_dir)
        .with_context(|| format!("failed to create log dir: {}", log_dir.display()))?;
    Ok(log_dir)
}

/// Write a JSONL entry to the session log.
pub fn append_jsonl(log_dir: &Path, entry: &serde_json::Value) -> Result<()> {
    use std::io::Write;
    let path = log_dir.join("session.jsonl");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("failed to open {}", path.display()))?;
    writeln!(file, "{}", serde_json::to_string(entry)?)?;
    Ok(())
}

/// Build the session metadata JSONL entry.
pub fn session_entry(session_id: &str, event_type: &str) -> serde_json::Value {
    json!({
        "type": format!("session.{event_type}"),
        "time": Utc::now().to_rfc3339(),
        "session_id": session_id,
        "agents": AGENT_IDS,
    })
}

/// Build an agent transcript JSONL entry.
pub fn transcript_entry(
    session_id: &str,
    agent: &str,
    model: &str,
    transcript_file: &str,
    line_count: usize,
) -> serde_json::Value {
    json!({
        "type": "agent.transcript",
        "time": Utc::now().to_rfc3339(),
        "session_id": session_id,
        "agent": agent,
        "model": model,
        "transcript_file": transcript_file,
        "line_count": line_count,
    })
}

/// Save a transcript string to a file and return the line count.
pub fn save_transcript(log_dir: &Path, agent: &str, content: &str) -> Result<usize> {
    let filename = format!("{agent}.transcript.txt");
    let path = log_dir.join(&filename);
    std::fs::write(&path, content)
        .with_context(|| format!("failed to write {}", path.display()))?;
    Ok(content.lines().count())
}

/// Copy queue state to the log directory.
pub fn copy_queue_state(queue_dir: &Path, log_dir: &Path) -> Result<()> {
    let dest = log_dir.join("queue");
    if queue_dir.exists() {
        copy_dir_recursive(queue_dir, &dest)?;
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let dest_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&entry.path(), &dest_path)?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), dest_path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_session_id_format() {
        let id = generate_session_id();
        // Format: YYYY-MM-DD-xxxxxxxx
        assert!(id.len() >= 18); // 10 (date) + 1 (-) + 8 (uuid)
        assert!(id.contains('-'));
        let parts: Vec<&str> = id.splitn(4, '-').collect();
        assert_eq!(parts.len(), 4); // year-month-day-uuid
    }

    #[test]
    fn test_create_log_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = create_log_dir(tmp.path(), "2026-04-01-abcd1234").unwrap();
        assert!(dir.exists());
        assert!(dir.ends_with("logs/sessions/2026-04-01-abcd1234"));
    }

    #[test]
    fn test_append_jsonl() {
        let tmp = tempfile::tempdir().unwrap();
        let entry1 = json!({"type": "test", "value": 1});
        let entry2 = json!({"type": "test", "value": 2});

        append_jsonl(tmp.path(), &entry1).unwrap();
        append_jsonl(tmp.path(), &entry2).unwrap();

        let content = std::fs::read_to_string(tmp.path().join("session.jsonl")).unwrap();
        let lines: Vec<&str> = content.trim().split('\n').collect();
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn test_session_entry() {
        let entry = session_entry("test-id", "snapshot");
        assert_eq!(entry["type"], "session.snapshot");
        assert_eq!(entry["session_id"], "test-id");
        assert_eq!(entry["agents"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn test_transcript_entry() {
        let entry = transcript_entry("test-id", "builder", "opus", "builder.transcript.txt", 42);
        assert_eq!(entry["agent"], "builder");
        assert_eq!(entry["model"], "opus");
        assert_eq!(entry["line_count"], 42);
    }

    #[test]
    fn test_save_transcript() {
        let tmp = tempfile::tempdir().unwrap();
        let content = "line 1\nline 2\nline 3\n";
        let count = save_transcript(tmp.path(), "builder", content).unwrap();
        assert_eq!(count, 3);
        assert!(tmp.path().join("builder.transcript.txt").exists());
    }

    #[test]
    fn test_copy_queue_state() {
        let tmp = tempfile::tempdir().unwrap();

        // Create fake queue
        let queue_dir = tmp.path().join("queue");
        std::fs::create_dir_all(queue_dir.join("inbox")).unwrap();
        std::fs::write(queue_dir.join("inbox/lead.yaml"), "messages:").unwrap();
        std::fs::create_dir_all(queue_dir.join("tasks")).unwrap();
        std::fs::write(queue_dir.join("tasks/builder.yaml"), "task:").unwrap();

        // Copy to log dir
        let log_dir = tmp.path().join("logs");
        std::fs::create_dir_all(&log_dir).unwrap();
        copy_queue_state(&queue_dir, &log_dir).unwrap();

        assert!(log_dir.join("queue/inbox/lead.yaml").exists());
        assert!(log_dir.join("queue/tasks/builder.yaml").exists());
    }
}
