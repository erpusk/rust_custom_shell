use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};

// Choose which binary to test. Override with: SHELL_BIN=/path/to/other/shell cargo test
fn shell_bin() -> String {
    std::env::var("SHELL_BIN").unwrap_or_else(|_| env!("CARGO_BIN_EXE_assignment_rust").to_string())
}

fn test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("shelltest_{}", name));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

// Runs the shell inside `dir`, feeds it `input`, returns (stdout, stderr)
fn run_shell(input: &str, dir: &PathBuf) -> (String, String) {
    let (stdout, stderr, _) = run_shell_with_status(input, dir);
    (stdout, stderr)
}

fn run_shell_with_status(input: &str, dir: &PathBuf) -> (String, String, ExitStatus) {
    let mut child = Command::new(shell_bin())
        .current_dir(dir)
        .env("HOME", dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // The temporary stdin handle is dropped at the end of this line, which closes the input and makes the shell exit.
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();

    let output = child.wait_with_output().unwrap();
    (
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
        output.status,
    )
}

#[test]
fn pwd_prints_current_dir() {
    let dir = test_dir("pwd");
    let (out, _) = run_shell("pwd\n", &dir);
    assert!(out.contains(dir.to_str().unwrap()));
}

#[test]
fn cd_changes_directory() {
    let dir = test_dir("cd");
    fs::create_dir(dir.join("sub")).unwrap();
    let (out, _) = run_shell("cd sub\npwd\n", &dir);
    let expected = dir.join("sub");
    assert!(out.contains(expected.to_str().unwrap()));
}

#[test]
fn cd_to_missing_dir_prints_error() {
    let dir = test_dir("cd_missing");
    let (_, err) = run_shell("cd nonexistent\n", &dir);
    assert!(err.contains("cd: nonexistent"));
}

#[test]
fn ls_lists_files() {
    let dir = test_dir("ls");
    fs::write(dir.join("text1.txt"), "").unwrap();
    fs::write(dir.join("text2.txt"), "").unwrap();
    let (out, _) = run_shell("ls\n", &dir);
    assert!(out.contains("text1.txt"));
    assert!(out.contains("text2.txt"));
}

#[test]
fn alias_can_be_defined_and_used() {
    let dir = test_dir("alias");
    fs::write(dir.join("hello.txt"), "").unwrap();
    let (out, _) = run_shell("alias ll=\"ls\"\nll\n", &dir);
    assert!(out.contains("hello.txt"));
}

#[test]
fn alias_without_arguments_lists_aliases() {
    let dir = test_dir("alias_list");
    let (out, _) = run_shell("alias ll=\"ls\"\nalias\n", &dir);
    assert!(out.contains("alias ll='ls'"));
}

#[test]
fn tilde_expands_to_home() {
    let dir = test_dir("tilde");
    fs::create_dir(dir.join("sub")).unwrap();
    let (out, _) = run_shell("cd sub\necho ~\n", &dir);
    assert!(out.lines().any(|line| line == dir.to_str().unwrap()));
}

#[test]
fn dot_expands_to_current_dir() {
    let dir = test_dir("dot");
    fs::create_dir(dir.join("sub")).unwrap();
    let (out, _) = run_shell("cd sub\necho .\n", &dir);
    let expected = dir.join("sub");
    assert!(out.lines().any(|line| line == expected.to_str().unwrap()));
}

#[test]
fn star_expands_to_matching_files() {
    let dir = test_dir("star");
    fs::write(dir.join("a.rs"), "").unwrap();
    fs::write(dir.join("b.rs"), "").unwrap();
    fs::write(dir.join("c.txt"), "").unwrap();
    let (out, _) = run_shell("echo *.rs\n", &dir);
    assert!(out.contains("a.rs b.rs"));
    assert!(!out.contains("c.txt"));
}

#[test]
fn quoted_wildcard_stays_literal() {
    let dir = test_dir("quoted_glob");
    fs::write(dir.join("match.rs"), "").unwrap();
    let (out, _) = run_shell("echo \"*.rs\"\n", &dir);
    assert_eq!(out.trim(), "*.rs");
}

#[test]
fn stdout_redirect_writes_file() {
    let dir = test_dir("redirect_out");
    run_shell("echo hello > out.txt\n", &dir);
    let content = fs::read_to_string(dir.join("out.txt")).unwrap();
    assert_eq!(content.trim(), "hello");
}

#[test]
fn stderr_redirect_writes_file() {
    let dir = test_dir("redirect_err");
    run_shell("ls nonexistent 2> err.txt\n", &dir);
    let content = fs::read_to_string(dir.join("err.txt")).unwrap();
    assert!(content.contains("nonexistent"));
}

#[test]
fn chaining_with_semicolon_and_and() {
    let dir = test_dir("chain");
    let (out, _) = run_shell("echo one ; echo two\ncat missing && echo skipped\n", &dir);
    assert!(out.contains("one"));
    assert!(out.contains("two"));
    assert!(!out.contains("skipped"));
}

#[test]
fn quoted_arguments_preserve_whitespace() {
    let dir = test_dir("quoted_whitespace");
    let (out, _) = run_shell("echo \" ~    ^&*()\"\n", &dir);
    assert_eq!(out.trim_end(), " ~    ^&*()");
}

#[test]
fn adjacent_quoted_and_unquoted_text_is_one_argument() {
    let dir = test_dir("adjacent_quotes");
    let (out, _) = run_shell("echo foo\" bar\"\n", &dir);
    assert_eq!(out.trim(), "foo bar");
}

#[test]
fn logical_or_runs_after_failure() {
    let dir = test_dir("logical_or");
    let (out, _) = run_shell("false || echo fallback\n", &dir);
    assert_eq!(out.trim(), "fallback");
}

#[test]
fn redirect_accepts_quoted_arguments() {
    let dir = test_dir("quoted_redirect");
    run_shell("echo \"hello world\" > out.txt\n", &dir);
    let content = fs::read_to_string(dir.join("out.txt")).unwrap();
    assert_eq!(content.trim(), "hello world");
}

#[test]
fn external_commands_can_be_piped_in_a_chain() {
    let dir = test_dir("external_pipeline");
    let (out, _) = run_shell("printf abc | tr a-z A-Z | cat\n", &dir);
    assert_eq!(out.trim(), "ABC");
}

#[test]
fn printf_backslash_escapes_survive_quoted_pipeline_arguments() {
    let dir = test_dir("printf_escapes");
    let (out, _) = run_shell(
        "printf \"foo\\nbar\\nbaz\" | head -n 2 | tail -n 1 | cat\n",
        &dir,
    );
    assert_eq!(out.trim(), "bar");
}

#[test]
fn builtin_output_can_be_piped_to_an_external_command() {
    let dir = test_dir("builtin_pipeline");
    fs::write(dir.join("listed.txt"), "").unwrap();
    let (out, _) = run_shell("ls | cat\n", &dir);
    assert!(out.lines().any(|line| line == "listed.txt"));
}

#[test]
fn pipeline_handles_large_output() {
    let dir = test_dir("large_pipeline");
    let (out, _) = run_shell("head -c 100000 /dev/zero | wc -c\n", &dir);
    assert_eq!(out.trim(), "100000");
}

#[test]
fn pipeline_stages_support_stdout_and_stderr_redirects() {
    let dir = test_dir("pipeline_redirects");
    run_shell(
        "printf abc | cat > out.txt\nbash -c \"echo err >&2\" 2> err.txt | cat\n",
        &dir,
    );
    assert_eq!(fs::read_to_string(dir.join("out.txt")).unwrap(), "abc");
    assert!(fs::read_to_string(dir.join("err.txt"))
        .unwrap()
        .contains("err"));
}

#[test]
fn parenthesized_shell_binary_can_be_a_pipeline_stage() {
    let dir = test_dir("self_pipeline");
    let input = format!("echo 'echo inner' | ({})\n", shell_bin());
    let (out, _) = run_shell(&input, &dir);
    assert!(out.lines().any(|line| line == "inner"));
}

#[test]
fn variables_expand_in_double_quotes_and_assignments_persist() {
    let dir = test_dir("variables_simple");
    let (out, _) = run_shell("FOO=123; BAR=abc; echo \"$BAR $FOO\"\n", &dir);
    assert_eq!(out.trim(), "abc 123");
}

#[test]
fn environment_variables_expand_in_both_supported_forms() {
    let dir = test_dir("environment_variables");
    let (out, _) = run_shell("echo \"$HOME ${HOME}\"\n", &dir);
    assert_eq!(out.trim(), format!("{} {}", dir.display(), dir.display()));
}

#[test]
fn single_quotes_keep_variable_references_literal() {
    let dir = test_dir("variables_literal");
    let (out, _) = run_shell("BAR=abc; FOO='$BAR'; echo \"$FOO\"\n", &dir);
    assert_eq!(out.trim(), "$BAR");
}

#[test]
fn unset_variables_expand_to_empty() {
    let dir = test_dir("variables_unset");
    let (out, _) = run_shell("FOO=123; echo \"a $BAR $FOO\"\n", &dir);
    assert_eq!(out.trim(), "a  123");
}

#[test]
fn last_status_expands_and_becomes_process_exit_status() {
    let dir = test_dir("last_status");
    let (out, _, status) = run_shell_with_status("false; echo $?; false\n", &dir);
    assert_eq!(out.trim(), "1");
    assert_eq!(status.code(), Some(1));
}

#[test]
fn aliases_expand_through_chains() {
    let dir = test_dir("alias_chain");
    let input = "alias a=echo; alias b=a; alias c=\"b foo\"; c\n";
    let (out, _) = run_shell(input, &dir);
    assert_eq!(out.trim(), "foo");
}

#[test]
fn alias_cycles_report_an_error_and_shell_continues() {
    let dir = test_dir("alias_cycle");
    let input = "alias a=b; alias b=a; a; echo alive\n";
    let (out, err) = run_shell(input, &dir);
    assert!(err.contains("alias: expansion loop"));
    assert_eq!(out.trim(), "alive");
}

#[test]
fn background_command_does_not_block_foreground_commands() {
    let dir = test_dir("background_nonblocking");
    let input = "bash -c \"sleep 0.2; touch done\" &\ntest ! -e done && echo immediate\nwait\n";
    let (out, _) = run_shell(input, &dir);
    assert!(out.lines().any(|line| line == "immediate"));
    assert!(dir.join("done").exists());
}

#[test]
fn wait_waits_for_background_jobs() {
    let dir = test_dir("background_wait");
    let input = "bash -c \"sleep 0.1; touch done\" &\nwait\ntest -e done && echo waited\n";
    let (out, _) = run_shell(input, &dir);
    assert!(out.lines().any(|line| line == "waited"));
}

#[test]
fn background_commands_do_not_consume_shell_stdin() {
    let dir = test_dir("background_stdin");
    let input =
        "cat > /dev/null &\necho foo\ncat > /dev/null &\necho bar\ncat > /dev/null &\necho baz\n";
    let (out, _) = run_shell(input, &dir);
    assert_eq!(out.lines().collect::<Vec<_>>(), ["foo", "bar", "baz"]);
}
