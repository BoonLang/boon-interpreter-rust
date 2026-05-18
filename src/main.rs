use boon_interpreter_rust::{AppSession, SourceEvent, verify};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "boon-interpreter-rust")]
#[command(about = "Small SOURCE-only Boon interpreter playground")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    Verify {
        #[arg(long, default_value = "target/boon-reports")]
        report_dir: PathBuf,
    },
    CellsSmoke,
}

fn main() -> miette::Result<()> {
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Verify {
        report_dir: PathBuf::from("target/boon-reports"),
    }) {
        Command::Verify { report_dir } => {
            let report = verify::run_all(&report_dir)?;
            println!("{}", serde_json::to_string_pretty(&report).unwrap());
        }
        Command::CellsSmoke => {
            let mut session = AppSession::load_examples()?;
            let before = session.cell_text(0, 0);
            session.dispatch_by_key("cell:0:0:display:double_click", SourceEvent::DoubleClick)?;
            session.dispatch_by_key("cell:0:0:editor:text", SourceEvent::Text("10".to_owned()))?;
            session.dispatch_by_key(
                "cell:0:0:editor:key_down",
                SourceEvent::KeyDown("Enter".to_owned()),
            )?;
            println!("A0: {before} -> {}", session.cell_text(0, 0));
            println!("A2: {}", session.cell_text(2, 0));
            println!("B0: {}", session.cell_text(0, 1));
        }
    }
    Ok(())
}
