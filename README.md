# Rust Shell Assignment

This project is a small Unix-like shell written in Rust for the university
assignment. It supports built-in and external commands, shell syntax parsing,
expansion, pipelines, redirection, command chaining, aliases, variables, and
background jobs.

## Requirements

- Rust and Cargo

## Run the shell

```bash
cargo run
```

The shell displays a `> ` prompt. Use `Ctrl-D` or the `exit` command to quit.

Supported features include:

- Built-ins: `cd`, `ls`, `pwd`, `alias`, `wait`, and `exit`
- External commands with basic arguments
- `~`, `.`, and `*` expansion
- Shell variables, environment variables, and `$?` status expansion
- Single-quoted literal text and double-quoted variable expansion
- `>` and `2>` output redirection
- Pipelines with `|`
- `;`, `&&`, and `||` command chaining
- Alias chains with cycle detection
- Background commands with `&` and `wait`
- Final command status as the shell process exit code
- Pest grammar for command parsing
- Command history, completion, and syntax highlighting through `rustyline`

## Run the tests

```bash
cargo test
```

The integration tests launch the compiled shell binary. To test a different
binary, set `SHELL_BIN`:

```bash
SHELL_BIN=/path/to/shell cargo test
```
