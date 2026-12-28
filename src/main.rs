use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::Editor;
use std::process::ExitCode;

mod builtins;
mod expand;
mod helper;
mod parser;
mod shell;

use helper::ShellHelper;

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let mut rl: Editor<ShellHelper, DefaultHistory> = Editor::new()?;
    rl.set_helper(Some(ShellHelper));

    let mut state = shell::ShellState::default();

    loop {
        let line = match rl.readline("> ") {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => continue, // Ctrl-C: new prompt
            Err(ReadlineError::Eof) => break,            // Ctrl-D: quit
            Err(e) => {
                eprintln!("readline error: {}", e);
                break;
            }
        };
        let _ = rl.add_history_entry(line.as_str());

        if !shell::run_line(&line, &mut state) {
            break;
        }
    }
    Ok(ExitCode::from(state.exit_status().clamp(0, 255) as u8))
}
