use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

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
