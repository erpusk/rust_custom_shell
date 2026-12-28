use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::builtins::Aliases;
use crate::parser::{Command as ParsedCommand, LogicalOp};
use crate::{builtins, expand, parser};

static NEXT_PIPE_FILE: AtomicU64 = AtomicU64::new(0);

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

            previous = if pipeline.commands.len() == 1 {
                run_command(&pipeline.commands[0], aliases)
            } else {
                run_pipeline(&pipeline.commands, aliases)
            };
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
    let words = command_words(command, aliases)?;
    if words.is_empty() {
        return Ok(Outcome::Success);
    }

    if words[0] == "alias" {
        let result = builtins::alias(&words[1..].join(" "), aliases);
        return Ok(print_builtin_result(result, None, None));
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

fn command_words(command: &ParsedCommand, aliases: &Aliases) -> Result<Vec<String>, String> {
    let mut words: Vec<String> = command.words.iter().map(|word| word.text.clone()).collect();
    if let Some(value) = words.first().and_then(|name| aliases.get(name)) {
        let replacement = parser::parse_line(value)?;
        let replacement_words = replacement
            .items
            .first()
            .and_then(|item| item.expression.pipelines.first())
            .and_then(|pipeline| pipeline.commands.first())
            .map(|command| {
                command
                    .words
                    .iter()
                    .map(|word| word.text.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        words.splice(0..1, replacement_words);
    }
    Ok(words)
}

fn run_pipeline(commands: &[ParsedCommand], aliases: &mut Aliases) -> Outcome {
    let mut temporary_files = PipelineFiles::default();
    let mut previous_output = None;
    let mut outcome = Outcome::Success;

    for (index, command) in commands.iter().enumerate() {
        let words = match command_words(command, aliases) {
            Ok(words) => words,
            Err(message) => {
                eprintln!("{}", message);
                outcome = Outcome::Failure;
                continue;
            }
        };
        if words.is_empty() {
            continue;
        }

        let is_last = index + 1 == commands.len();
        let (next_output_path, next_output_file) = if is_last {
            (None, None)
        } else {
            match temporary_files.create() {
                Ok(output) => (Some(output.0), Some(output.1)),
                Err(message) => {
                    eprintln!("{}", message);
                    return Outcome::Failure;
                }
            }
        };

        let mut stdout_path = None;
        let mut stderr_path = None;
        for redirect in &command.redirects {
            match redirect.fd {
                parser::RedirectFd::Stdout => stdout_path = Some(redirect.target.text.clone()),
                parser::RedirectFd::Stderr => stderr_path = Some(redirect.target.text.clone()),
            }
        }

        let stdout_file = match stdout_path {
            Some(path) => match open_file(Some(path)) {
                Ok(file) => file,
                Err(message) => {
                    eprintln!("{}", message);
                    outcome = Outcome::Failure;
                    previous_output = next_output_path;
                    continue;
                }
            },
            None => next_output_file,
        };
        let stderr_file = match open_file(stderr_path) {
            Ok(file) => file,
            Err(message) => {
                eprintln!("{}", message);
                outcome = Outcome::Failure;
                previous_output = next_output_path;
                continue;
            }
        };
        let stdin_file = match previous_output.as_ref() {
            Some(path) => match File::open(path) {
                Ok(file) => Some(file),
                Err(error) => {
                    eprintln!("{}: {}", path.display(), error);
                    outcome = Outcome::Failure;
                    previous_output = next_output_path;
                    continue;
                }
            },
            None => None,
        };

        let command_name = normalize_command_name(&words[0]);
        let args = expand::expand(&words[1..]);
        outcome = if command_name == "exit" {
            Outcome::Success
        } else if matches!(command_name.as_str(), "cd" | "ls" | "pwd") {
            let original_dir = if command_name == "cd" {
                std::env::current_dir().ok()
            } else {
                None
            };
            let result = run_builtin(&command_name, &args);
            if let Some(path) = original_dir {
                let _ = std::env::set_current_dir(path);
            }
            write_builtin_result(result, stdout_file, stderr_file)
        } else {
            run_external_with_input(&command_name, &args, stdin_file, stdout_file, stderr_file)
        };

        previous_output = next_output_path;
    }

    outcome
}

fn normalize_command_name(name: &str) -> String {
    name.strip_prefix('(')
        .and_then(|name| name.strip_suffix(')'))
        .unwrap_or(name)
        .to_string()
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
fn print_builtin_result(
    result: Result<String, String>,
    out_file: Option<File>,
    err_file: Option<File>,
) -> Outcome {
    write_builtin_result(result, out_file, err_file)
}

fn write_builtin_result(
    result: Result<String, String>,
    out_file: Option<File>,
    err_file: Option<File>,
) -> Outcome {
    let outcome = if result.is_ok() {
        Outcome::Success
    } else {
        Outcome::Failure
    };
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
fn run_external(
    command: &str,
    args: &[String],
    out_file: Option<File>,
    err_file: Option<File>,
) -> Outcome {
    run_external_with_input(command, args, None, out_file, err_file)
}

fn run_external_with_input(
    command: &str,
    args: &[String],
    in_file: Option<File>,
    out_file: Option<File>,
    err_file: Option<File>,
) -> Outcome {
    let mut process = Command::new(command);
    process.args(args);

    if let Some(file) = in_file {
        process.stdin(Stdio::from(file));
    }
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

#[derive(Default)]
struct PipelineFiles {
    paths: Vec<PathBuf>,
}

impl PipelineFiles {
    fn create(&mut self) -> Result<(PathBuf, File), String> {
        loop {
            let id = NEXT_PIPE_FILE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "assignment_rust_pipe_{}_{}",
                std::process::id(),
                id
            ));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    self.paths.push(path.clone());
                    return Ok((path, file));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("{}: {}", path.display(), error)),
            }
        }
    }
}

impl Drop for PipelineFiles {
    fn drop(&mut self) {
        for path in &self.paths {
            let _ = std::fs::remove_file(path);
        }
    }
}
