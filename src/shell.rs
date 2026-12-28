use std::fs::File;
use std::io::Write;
use std::process::{Command, Stdio};

use crate::{builtins, expand, parser};
use crate::builtins::Aliases;
use crate::parser::{Command as ParsedCommand, LogicalOp};

enum Outcome {
    Success,
    Failure,
    Exit, // stop the whole shell
}

// Runs one line. Returns false if the shell should exit.
pub fn run_line(line: &str, aliases: &mut Aliases) -> bool {
    let parsed = match parser::parse_line(line) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{}", message);
            return true;
        }
    };

    for item in parsed.items {
        let mut previous = Outcome::Success;
        for (index, pipeline) in item.expression.pipelines.iter().enumerate() {
            if index > 0 {
                let should_run = match item.expression.operators[index - 1] {
                    LogicalOp::And => matches!(previous, Outcome::Success),
                    LogicalOp::Or => matches!(previous, Outcome::Failure),
                };
                if !should_run {
                    continue;
                }
            }

            if pipeline.commands.len() != 1 {
                eprintln!("pipelines are not supported yet");
                previous = Outcome::Failure;
                continue;
            }

            previous = run_command(&pipeline.commands[0], aliases);
            if matches!(previous, Outcome::Exit) {
                return false;
            }
        }
    }
    true
}

fn run_command(command: &ParsedCommand, aliases: &mut Aliases) -> Outcome {
    match run(command, aliases) {
        Ok(outcome) => outcome,
        Err(message) => {
            eprintln!("{}", message);
            Outcome::Failure
        }
    }
}

// Does the real work. An Err here means "print this message and carry on".
// The `?` after a call means: if it failed, stop and return that error.
fn run(command: &ParsedCommand, aliases: &mut Aliases) -> Result<Outcome, String> {
    let mut words: Vec<String> = command.words.iter().map(|word| word.text.clone()).collect();
    if words.is_empty() {
        return Ok(Outcome::Success);
    }

    if words[0] == "alias" {
        let result = builtins::alias(&words[1..].join(" "), aliases);
        return Ok(print_builtin_result(result, None, None));
    }

    if let Some(value) = aliases.get(&words[0]) {
        let replacement = parser::parse_line(value)?;
        let replacement_words = replacement
            .items
            .first()
            .and_then(|item| item.expression.pipelines.first())
            .and_then(|pipeline| pipeline.commands.first())
            .map(|command| command.words.iter().map(|word| word.text.clone()).collect::<Vec<_>>())
            .unwrap_or_default();
        words.splice(0..1, replacement_words);
    }

    let command_name = words[0].as_str();
    let args = expand::expand(&words[1..]);

    let mut stdout_file = None;
    let mut stderr_file = None;
    for redirect in &command.redirects {
        let file = Some(redirect.target.text.clone());
        match redirect.fd {
            parser::RedirectFd::Stdout => stdout_file = file,
            parser::RedirectFd::Stderr => stderr_file = file,
        }
    }

    // Open the redirect files (like a real shell, before running)
    let out_file = open_file(stdout_file)?;
    let err_file = open_file(stderr_file)?;

    // execute
    if command_name == "exit" {
        return Ok(Outcome::Exit);
    }

    if command_name == "cd" || command_name == "ls" || command_name == "pwd" {
        let result = run_builtin(command_name, &args);
        Ok(print_builtin_result(result, out_file, err_file))
    } else {
        Ok(run_external(command_name, &args, out_file, err_file))
    }
}

// Opens (creates) the file if a name was given
fn open_file(name: Option<String>) -> Result<Option<File>, String> {
    match name {
        None => Ok(None),
        Some(path) => match File::create(&path) {
            Ok(file) => Ok(Some(file)),
            Err(e) => Err(format!("{}: {}", path, e)),
        },
    }
}

// Builtins return Ok(output text) or Err(error message)
fn run_builtin(command: &str, args: &[String]) -> Result<String, String> {
    match command {
        "cd" => builtins::cd(args),
        "ls" => builtins::ls(args),
        _ => builtins::pwd(),
    }
}

// Puts the builtin's text in the redirect file, or prints it if there is none
fn print_builtin_result(result: Result<String, String>, out_file: Option<File>, err_file: Option<File>) -> Outcome {
    let outcome = if result.is_ok() { Outcome::Success } else { Outcome::Failure };
    match result {
        Ok(text) => write_or_print(text, out_file, false),
        Err(message) => write_or_print(message + "\n", err_file, true),
    }
    outcome
}

// If there is a file, write the text into it. Otherwise print to the terminal
// (stderr if is_error is true, stdout if false).
fn write_or_print(text: String, file: Option<File>, is_error: bool) {
    match file {
        Some(mut f) => {
            let _ = f.write_all(text.as_bytes());
        }
        None => {
            if is_error {
                eprint!("{}", text);
            } else {
                print!("{}", text);
            }
        }
    }
}

// Starts an external program, with its output going to the files if redirected
fn run_external(command: &str, args: &[String], out_file: Option<File>, err_file: Option<File>) -> Outcome{
    let mut process = Command::new(command);
    process.args(args);

    if let Some(file) = out_file {
        process.stdout(Stdio::from(file));
    }
    if let Some(file) = err_file {
        process.stderr(Stdio::from(file));
    }

    match process.status() {
        Ok(status) if status.success() => Outcome::Success,
        Ok(_) => Outcome::Failure, // the program ran but exited with an error
        Err(e) => {
            eprintln!("{}: {}", command, e);
            Outcome::Failure // the program couldn't even start
        }
    }
}