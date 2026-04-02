# orchestra

Claude Code multi-agent development system. Lead, Planner, Builder, Checker, Writer agents collaborate via tmux sessions, state machine pipeline, and file-based communication.

## Quick Start

```bash
cd orchestra
cargo build --release
sudo ln -s "$(pwd)/target/release/orchestra" /usr/local/bin/orchestra

# Shell aliases (~/.zshrc)
alias css='tmux attach-session -t orchestra'
alias csm='tmux attach-session -t orchestra-agents'

# Launch
orchestra start ~/workspace/my-project
```

## Commands

```bash
orchestra start [target-repo]   # Launch all agents
orchestra stop                  # Save logs and kill sessions
orchestra status                # Show pipeline state
orchestra snapshot              # Save logs without stopping
```

## Architecture

```
┌─ orchestra (lead session) ──────────────────────────────────┐
│  lead (Opus): User interaction, task delegation              │
└──────────────────────────────────────────────────────────────┘
┌─ orchestra-agents (2x2 grid) ───────────────────────────────┐
│  planner (Opus)     │  builder (Opus)                        │
│  Plan Mode          │  Code implementation                   │
├─────────────────────┼────────────────────────────────────────┤
│  checker (Sonnet)   │  writer (Sonnet)                       │
│  Code review        │  Documentation                         │
└─────────────────────┴────────────────────────────────────────┘
```

## Requirements

- Rust (for building)
- [Claude Code CLI](https://docs.anthropic.com/en/docs/claude-code)
- [GitHub CLI (gh)](https://cli.github.com/)
- tmux
- fswatch (`brew install fswatch` on macOS)
- Python 3 (for legacy inbox scripts)

## License

MIT
