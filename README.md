# Rust Shell Assignment

This project is a small Unix-like shell written in Rust for the university
assignment. The current milestone covers the integration-test stage: built-in
commands, external commands, expansion, redirection, command chaining, aliases,
and automated tests that run against the compiled binary.

## Requirements

- Rust and Cargo

## Run the shell

```bash
cargo run
```

The shell displays a `> ` prompt. Use `Ctrl-D` or the `exit` command to quit.

Supported features include:

- Built-ins: `cd`, `ls`, `pwd`, `alias`, and `exit`
- External commands with basic arguments
- `~`, `.`, and simple `*` expansion
- `>` and `2>` output redirection
- `;` and `&&` command chaining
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

The assignment specification is available in the
[ITS8020 homework description](https://github.com/kilpkonn/its8020-materials/blob/master/hw.md#homework).
