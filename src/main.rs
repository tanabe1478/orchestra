mod cli;
mod pipeline;
mod queue;
mod tmux;
mod watcher;

use clap::Parser;

fn main() {
    let cli = cli::Cli::parse();

    match cli.command {
        cli::Command::Start { target_repo, model } => {
            println!("orchestra start: target={} model={}", target_repo.display(), model);
            // TODO: implement start
        }
        cli::Command::Stop => {
            println!("orchestra stop");
            // TODO: implement stop
        }
        cli::Command::Status => {
            println!("orchestra status");
            // TODO: implement status
        }
        cli::Command::Snapshot => {
            println!("orchestra snapshot");
            // TODO: implement snapshot
        }
    }
}
