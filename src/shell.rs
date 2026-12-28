use std::collections::HashMap;
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::builtins::Aliases;
use crate::parser::{Command as ParsedCommand, LogicalOp};
use crate::{builtins, expand, parser};

static NEXT_PIPE_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
pub struct ShellState {
    aliases: Aliases,
    variables: HashMap<String, String>,
    last_status: i32,
    jobs: Vec<Child>,
}

impl ShellState {
    pub fn exit_status(&self) -> i32 {
        self.last_status
    }
}

enum Outcome {
    Success,
    Failure,
    Exit, // stop the whole shell
}

struct ShellWord {
    text: String,
    expand_glob: bool,
}

impl Outcome {
    fn status(&self) -> i32 {
        match self {
            Outcome::Success | Outcome::Exit => 0,
            Outcome::Failure => 1,
        }
    }
}

// Runs one line. Returns false if the shell should exit.
pub fn run_line(line: &str, state: &mut ShellState) -> bool {
    let parsed = match parser::parse_line(line) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{}", message);
            state.last_status = 2;
            return true;
        }
    };

    for item in parsed.items {
        if item.background {
            let outcome = if item.expression.pipelines.len() == 1
                && item.expression.operators.is_empty()
                && item.expression.pipelines[0].commands.len() == 1
            {
                run_background_command(&item.expression.pipelines[0].commands[0], state)
            } else {
                eprintln!("background pipelines and command chains are not supported yet");
                Outcome::Failure
            };
            state.last_status = outcome.status();
            continue;
        }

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

            let outcome = if pipeline.commands.len() == 1 {
                run_command(&pipeline.commands[0], state)
            } else {
                run_pipeline(&pipeline.commands, state)
            };
            if !matches!(outcome, Outcome::Exit) {
                state.last_status = outcome.status();
            }
            previous = outcome;
            if matches!(previous, Outcome::Exit) {
                return false;
            }
        }
    }
    true
}

fn run_command(command: &ParsedCommand, state: &mut ShellState) -> Outcome {
    match run(command, state) {
        Ok(outcome) => outcome,
        Err(message) => {
            eprintln!("{}", message);
            Outcome::Failure
        }
    }
}

// Does the real work. An Err here means "print this message and carry on".
// The `?` after a call means: if it failed, stop and return that error.
fn run(command: &ParsedCommand, state: &mut ShellState) -> Result<Outcome, String> {
    if command
        .words
        .first()
        .is_some_and(|word| word.text == "alias")
    {
        let arguments = command.words[1..]
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let result = builtins::alias(&arguments, &mut state.aliases);
        return Ok(print_builtin_result(result, None, None));
    }

    let words = apply_assignments(command_words(command, state)?, state);
    if words.is_empty() {
        return Ok(Outcome::Success);
    }

    let command_name = words[0].text.as_str();
    let args = expand_arguments(&words[1..]);

    let mut stdout_file = None;
    let mut stderr_file = None;
    for redirect in &command.redirects {
        let file = Some(expand_word(&redirect.target, state));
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
    if command_name == "wait" {
        return Ok(wait_for_jobs(state));
    }

    if command_name == "cd" || command_name == "ls" || command_name == "pwd" {
        let result = run_builtin(command_name, &args);
        Ok(print_builtin_result(result, out_file, err_file))
    } else {
        Ok(run_external(command_name, &args, out_file, err_file))
    }
}

fn run_background_command(command: &ParsedCommand, state: &mut ShellState) -> Outcome {
    if command
        .words
        .first()
        .is_some_and(|word| word.text == "alias")
    {
        return match run(command, state) {
            Ok(outcome) => outcome,
            Err(message) => {
                eprintln!("{}", message);
                Outcome::Failure
            }
        };
    }

    let words = match command_words(command, state) {
        Ok(words) => apply_assignments(words, state),
        Err(message) => {
            eprintln!("{}", message);
            return Outcome::Failure;
        }
    };
    if words.is_empty() || words[0].text == "exit" {
        return Outcome::Success;
    }
    if words[0].text == "wait" {
        return wait_for_jobs(state);
    }

    let command_name = normalize_command_name(&words[0].text);
    let args = expand_arguments(&words[1..]);
    let mut stdout_path = None;
    let mut stderr_path = None;
    for redirect in &command.redirects {
        match redirect.fd {
            parser::RedirectFd::Stdout => stdout_path = Some(expand_word(&redirect.target, state)),
            parser::RedirectFd::Stderr => stderr_path = Some(expand_word(&redirect.target, state)),
        }
    }

    let stdout_file = match open_file(stdout_path) {
        Ok(file) => file,
        Err(message) => {
            eprintln!("{}", message);
            return Outcome::Failure;
        }
    };
    let stderr_file = match open_file(stderr_path) {
        Ok(file) => file,
        Err(message) => {
            eprintln!("{}", message);
            return Outcome::Failure;
        }
    };

    let mut process = Command::new(&command_name);
    process.args(&args).stdin(Stdio::null());
    if let Some(file) = stdout_file {
        process.stdout(Stdio::from(file));
    }
    if let Some(file) = stderr_file {
        process.stderr(Stdio::from(file));
    }

    match process.spawn() {
        Ok(child) => {
            state.jobs.push(child);
            Outcome::Success
        }
        Err(error) => {
            eprintln!("{}: {}", command_name, error);
            Outcome::Failure
        }
    }
}

fn wait_for_jobs(state: &mut ShellState) -> Outcome {
    let mut outcome = Outcome::Success;
    for mut job in state.jobs.drain(..) {
        match job.wait() {
            Ok(status) if status.success() => outcome = Outcome::Success,
            Ok(_) | Err(_) => outcome = Outcome::Failure,
        }
    }
    outcome
}

fn command_words(command: &ParsedCommand, state: &ShellState) -> Result<Vec<ShellWord>, String> {
    let mut words: Vec<ShellWord> = command
        .words
        .iter()
        .map(|word| ShellWord {
            text: expand_word(word, state),
            expand_glob: word.expand_glob,
        })
        .collect();
    let mut visited = HashSet::new();

    loop {
        let Some(alias_name) = words
            .first()
            .map(|word| &word.text)
            .filter(|name| state.aliases.contains_key(*name))
            .cloned()
        else {
            break;
        };
        if !visited.insert(alias_name.clone()) {
            return Err(format!("alias: expansion loop involving '{}'", alias_name));
        }

        let alias_value = state.aliases.get(&alias_name).unwrap();
        let replacement = parser::parse_line(alias_value)?;
        let replacement_words = replacement
            .items
            .first()
            .and_then(|item| item.expression.pipelines.first())
            .and_then(|pipeline| pipeline.commands.first())
            .map(|command| {
                command
                    .words
                    .iter()
                    .map(|word| ShellWord {
                        text: expand_word(word, state),
                        expand_glob: word.expand_glob,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let mut expanded_words = replacement_words;
        expanded_words.extend(words.into_iter().skip(1));
        words = expanded_words;
    }
    Ok(words)
}

fn expand_arguments(words: &[ShellWord]) -> Vec<String> {
    let arguments: Vec<String> = words.iter().map(|word| word.text.clone()).collect();
    let glob_allowed: Vec<bool> = words.iter().map(|word| word.expand_glob).collect();
    expand::expand_with_glob(&arguments, &glob_allowed)
}

fn expand_word(word: &parser::Word, state: &ShellState) -> String {
    word.segments
        .iter()
        .map(|segment| {
            if segment.expand_variables {
                expand_variables(&segment.text, &state.variables, state.last_status)
            } else {
                segment.text.clone()
            }
        })
        .collect()
}

fn expand_variables(input: &str, variables: &HashMap<String, String>, last_status: i32) -> String {
    let characters: Vec<char> = input.chars().collect();
    let mut result = String::new();
    let mut index = 0;

    while index < characters.len() {
        if characters[index] != '$' || index + 1 == characters.len() {
            result.push(characters[index]);
            index += 1;
            continue;
        }

        let next = characters[index + 1];
        if next == '?' {
            result.push_str(&last_status.to_string());
            index += 2;
        } else if next == '{' {
            if let Some(offset) = characters[index + 2..].iter().position(|ch| *ch == '}') {
                let end = index + 2 + offset;
                let name: String = characters[index + 2..end].iter().collect();
                let value = variables
                    .get(&name)
                    .cloned()
                    .or_else(|| std::env::var(&name).ok());
                if let Some(value) = value {
                    result.push_str(&value);
                }
                index = end + 1;
            } else {
                result.push('$');
                index += 1;
            }
        } else if is_variable_start(next) {
            let mut end = index + 2;
            while end < characters.len() && is_variable_character(characters[end]) {
                end += 1;
            }
            let name: String = characters[index + 1..end].iter().collect();
            let value = variables
                .get(&name)
                .cloned()
                .or_else(|| std::env::var(&name).ok());
            if let Some(value) = value {
                result.push_str(&value);
            }
            index = end;
        } else {
            result.push('$');
            index += 1;
        }
    }

    result
}

fn is_variable_start(character: char) -> bool {
    character == '_' || character.is_ascii_alphabetic()
}

fn is_variable_character(character: char) -> bool {
    character == '_' || character.is_ascii_alphanumeric()
}

fn apply_assignments(mut words: Vec<ShellWord>, state: &mut ShellState) -> Vec<ShellWord> {
    let mut assignment_count = 0;
    for word in &words {
        let Some((name, value)) = word.text.split_once('=') else {
            break;
        };
        if name.is_empty()
            || !name.chars().enumerate().all(|(index, character)| {
                if index == 0 {
                    is_variable_start(character)
                } else {
                    is_variable_character(character)
                }
            })
        {
            break;
        }
        state.variables.insert(name.to_string(), value.to_string());
        assignment_count += 1;
    }
    words.drain(..assignment_count);
    words
}

fn run_pipeline(commands: &[ParsedCommand], state: &mut ShellState) -> Outcome {
    let mut temporary_files = PipelineFiles::default();
    let mut previous_output = None;
    let mut outcome = Outcome::Success;

    for (index, command) in commands.iter().enumerate() {
        let words = match command_words(command, state) {
            Ok(words) => words,
            Err(message) => {
                eprintln!("{}", message);
                outcome = Outcome::Failure;
                continue;
            }
        };
        let words = apply_assignments(words, state);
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
                parser::RedirectFd::Stdout => {
                    stdout_path = Some(expand_word(&redirect.target, state))
                }
                parser::RedirectFd::Stderr => {
                    stderr_path = Some(expand_word(&redirect.target, state))
                }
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

        let command_name = normalize_command_name(&words[0].text);
        let args = expand_arguments(&words[1..]);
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
