use std::borrow::Cow;
use std::env;
use std::fs::read_dir;

use rustyline::completion::{Completer, Pair};
use rustyline::highlight::{CmdKind, Highlighter};
use rustyline::{Context, Helper, Hinter, Validator};

const BUILTINS: [&str; 6] = ["cd", "ls", "pwd", "exit", "alias", "wait"];
const GREEN: &str = "\x1b[32m";
const RED: &str = "\x1b[31m";
const RESET: &str = "\x1b[0m";

#[derive(Helper, Hinter, Validator)]
pub struct ShellHelper;

// Every command name we know: builtins + everything in the PATH folders
fn all_commands() -> Vec<String> {
    let mut names: Vec<String> = BUILTINS.iter().map(|s| s.to_string()).collect();

    if let Ok(path) = env::var("PATH") {
        for dir in env::split_paths(&path) {
            if let Ok(entries) = read_dir(dir) {
                for entry in entries.flatten() {
                    names.push(entry.file_name().to_string_lossy().to_string());
                }
            }
        }
    }
    names
}

impl Completer for ShellHelper {
    type Candidate = Pair;

    fn complete(
        &self,
        line: &str,
        pos: usize,
        _ctx: &Context<'_>,
    ) -> rustyline::Result<(usize, Vec<Pair>)> {
        // Only look at the text before the cursor
        let before = &line[..pos];
        let start = before.rfind(' ').map(|i| i + 1).unwrap_or(0);
        let word = &before[start..];

        // First word: complete command names. Later words: file names.
        let mut names: Vec<String> = Vec::new();
        if start == 0 {
            names = all_commands();
        } else if let Ok(entries) = read_dir(".") {
            for entry in entries.flatten() {
                names.push(entry.file_name().to_string_lossy().to_string());
            }
        }

        names.retain(|n| n.starts_with(word));
        names.sort();
        names.dedup();

        let candidates = names
            .into_iter()
            .map(|n| Pair {
                display: n.clone(),
                replacement: n,
            })
            .collect();

        Ok((start, candidates))
    }
}

impl Highlighter for ShellHelper {
    // Color only the first word: green if it's a known command, red if not
    fn highlight<'l>(&self, line: &'l str, _pos: usize) -> Cow<'l, str> {
        let first = line.split(' ').next().unwrap_or("");
        if first.is_empty() {
            return Cow::Borrowed(line);
        }
        let color = if all_commands().iter().any(|c| c == first) {
            GREEN
        } else {
            RED
        };
        let rest = &line[first.len()..];
        Cow::Owned(format!("{}{}{}{}", color, first, RESET, rest))
    }

    // Without this, rustyline doesn't redraw colors while you type
    fn highlight_char(&self, _line: &str, _pos: usize, _kind: CmdKind) -> bool {
        true
    }
}
