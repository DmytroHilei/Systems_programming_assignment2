// SPDX-License-Identifier: MIT

//! Runs the AST.
//!   run_list      ; && || using $?
//!   run_pipeline  one command, or several joined by pipes
//!   run_single    builtin in the shell process, or spawn a child
//! Builtins must run in the shell itself: `cd` or `export` in a child changes nothing.

use std::fs::File;
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command as Process, ExitStatus, Stdio};

use crate::ast::{List, Pipeline, RedirectKind};
use crate::builtins::{is_builtin, run_builtin};
use crate::error::ShellError;
use crate::expand::Expanded;
use crate::shell::Shell;

// Where a command's stdout and stderr go, after the redirects are opened.
struct Redirections {
    stdout: Option<File>, // None = inherit (or the pipe)
    stderr: Option<File>,
}

// Runs a whole line, stores and returns the final $?.
pub fn run_list(list: &List, shell: &mut Shell) -> i32 {
    todo!()
}

// One pipeline -> its exit status (the status of the last command).
fn run_pipeline(pipeline: &Pipeline, shell: &mut Shell) -> i32 {
    todo!()
}

// No pipes: a builtin, a bare `NAME=value`, or an external program.
// Stage 2: no redirects or assignments yet, only builtin or program.
pub fn run_single(cmd: &Expanded, shell: &mut Shell) -> Result<i32, ShellError> {
    let Some(name) = cmd.argv.first() else {
        return Ok(shell.last_status); // Only `NAME=value`, no command (stage 6)
    };
    if is_builtin(name) {
        Ok(run_builtin(
            &cmd.argv,
            shell,
            &mut io::stdout(),
            &mut io::stderr(),
        ))
    } else {
        run_external(cmd, shell)
    }
}

// Starts a program, waits for it to finish, returns its exit status.
// The child shares the terminal: stdin, stdout and stderr are inherited.
fn run_external(cmd: &Expanded, shell: &Shell) -> Result<i32, ShellError> {
    let mut child = spawn(cmd, Stdio::inherit(), Stdio::inherit(), shell)?;
    let status = child
        .wait()
        .map_err(|e| ShellError::Io(format!("{}: wait", cmd.argv[0]), e))?;
    Ok(status_code(status))
}

// Several commands: each child's stdout becomes the next child's stdin.
// A builtin inside a pipe (e.g. `ls | grep x`) writes into a pipe instead of stdout.
fn run_piped(cmds: &[Expanded], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}

// Builds the std::process::Command and starts it. Not found -> CommandNotFound.
// A name without '/' is searched in $PATH by Command itself.
fn spawn(cmd: &Expanded, stdin: Stdio, stdout: Stdio, shell: &Shell) -> Result<Child, ShellError> {
    let Some((name, args)) = cmd.argv.split_first() else {
        return Err(ShellError::Usage(String::from("empty command")));
    };
    Process::new(name)
        .args(args) // Each argument as is: no splitting or globbing by the OS
        .envs(shell.exported_vars()) // Exported shell variables (stage 6)
        .envs(cmd.assignments.clone()) // `NAME=value cmd`: only for this command (stage 6)
        .stdin(stdin)
        .stdout(stdout)
        .spawn()
        .map_err(|e| spawn_error(name, e))
}

// Why a program did not start -> the error bash would give.
fn spawn_error(name: &str, e: io::Error) -> ShellError {
    match e.kind() {
        io::ErrorKind::NotFound => ShellError::CommandNotFound(name.to_string()), // 127
        io::ErrorKind::PermissionDenied => ShellError::NotExecutable(name.to_string()), // 126
        _ => ShellError::Io(name.to_string(), e),
    }
}

// Opens the files for > >> 2> 2>> &>. The last redirect of each stream wins.
fn open_redirects(redirects: &[(RedirectKind, String)]) -> Result<Redirections, ShellError> {
    todo!()
}

// Opens one file, truncating or appending.
fn open_file(path: &str, append: bool) -> Result<File, ShellError> {
    todo!()
}

// ExitStatus -> number for $?. Killed by signal N -> 128 + N, like bash.
fn status_code(status: ExitStatus) -> i32 {
    match status.code() {
        Some(code) => code, // Normal exit
        // No code means a signal ended it (ExitStatusExt::signal is Unix only)
        None => 128 + status.signal().unwrap_or(0),
    }
}

// Prints the error to stderr and returns its status.
// The only place that adds the "rshell: " prefix.
pub fn report(err: &ShellError, stderr: &mut dyn Write) -> i32 {
    // If even stderr fails there is nowhere left to complain, so the result is ignored
    let _ = writeln!(stderr, "rshell: {err}");
    err.status()
}
