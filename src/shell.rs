use std::fs::File;
use std::io::Write;
use std::process::{Command, Stdio};

use crate::{builtins, expand, redirect};
use crate::builtins::Aliases;

enum Outcome {
    Success,
    Failure,
    Exit, // stop the whole shell
}

// Runs one line. Returns false if the shell should exit.
pub fn run_line(line: &str, aliases: &mut Aliases) -> bool {
    for chain in line.split(';') {
        for command in chain.split("&&") {
            match run_command(command, aliases) {
                Outcome::Exit => return false,
                Outcome::Failure => break, //skip the rest of this && chain
                Outcome::Success => {}
            }
        }
    }
    true
}

fn run_command(command: &str, aliases: &mut Aliases) -> Outcome {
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
fn run(line: &str, aliases: &mut Aliases) -> Result<Outcome, String> {
    let line = line.trim();
    if line == "alias" || line.starts_with("alias ") {
        let result = builtins::alias(&line[5..], aliases);
        return Ok(print_builtin_result(result, None, None));
    }
    // if first word is an alias, swap it for its value
    let line = replace_alias(line, aliases);

    // parse
    let words: Vec<&str> = line.split_whitespace().collect();
    let (words, redirects) = redirect::parse(&words)?;
    if words.is_empty() {
        return Ok(Outcome::Success);
    }

    let command = words[0].as_str();
    let args = expand::expand(&words[1..]);

    // Open the redirect files (like a real shell, before running)
    let out_file = open_file(redirects.stdout_file)?;
    let err_file = open_file(redirects.stderr_file)?;

    // execute
    if command == "exit" {
        return Ok(Outcome::Exit);
    }

    if command == "cd" || command == "ls" || command == "pwd" {
        let result = run_builtin(command, &args);
        Ok(print_builtin_result(result, out_file, err_file))
    } else {
        Ok(run_external(command, &args, out_file, err_file))
    }
}

// if the first word is an alias, replace it with its value
// done only once, so 'alias ls="ls -l"' can't loop forever
fn replace_alias(line: &str, aliases: &Aliases) -> String {
    let first_word = line.split_whitespace().next().unwrap_or("");

    match aliases.get(first_word) {
        Some(value) => format!("{}{}", value, &line[first_word.len()..]),
        None => line.to_string(),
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