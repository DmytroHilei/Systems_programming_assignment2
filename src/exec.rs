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

use crate::ast::{ChainOp, List, Pipeline, RedirectKind};
use crate::builtins::{is_builtin, run_builtin};
use crate::error::ShellError;
use crate::expand::{Expanded, expand_command};
use crate::shell::Shell;

// Where a command's stdout and stderr go, after the redirects are opened.
struct Redirections {
    stdout: Option<File>, // None = inherit (or the pipe)
    stderr: Option<File>,
}

// Runs a whole line, stores and returns the final $?.
//   a ; b    b always runs
//   a && b   b runs only if a succeeded ($? == 0)
//   a || b   b runs only if a failed ($? != 0)
// A skipped pipeline keeps $?: in `false && x || echo y` the 1 from false reaches ||.
pub fn run_list(list: &List, shell: &mut Shell) -> i32 {
    // $? is stored after every pipeline, so `false; echo $?` prints 1
    shell.last_status = run_pipeline(&list.first, shell);
    for (op, pipeline) in &list.rest {
        if shell.exit_code.is_some() {
            break; // `exit` stops the rest of the line too
        }
        let run = match op {
            ChainOp::Seq => true,
            ChainOp::And => shell.last_status == 0,
            ChainOp::Or => shell.last_status != 0,
        };
        if run {
            shell.last_status = run_pipeline(pipeline, shell);
        }
    }
    shell.last_status
}

// One pipeline -> its exit status (the status of the last command).
// Errors are printed here, so one failed command does not stop `a; b`.
fn run_pipeline(pipeline: &Pipeline, shell: &mut Shell) -> i32 {
    let result = match pipeline.commands.as_slice() {
        // Expanded just before running: in `cd src; ls *.rs` the * sees the new folder
        [cmd] => expand_command(cmd, shell).and_then(|cmd| run_single(&cmd, shell)),
        _ => Err(ShellError::Usage(String::from(
            "pipes are not supported yet",
        ))),
    };
    match result {
        Ok(status) => status,
        Err(e) => report(&e, &mut io::stderr()),
    }
}

// No pipes: a builtin, a bare `NAME=value`, or an external program.
// Redirects come in stage 3, saving bare assignments in stage 6.
pub fn run_single(cmd: &Expanded, shell: &mut Shell) -> Result<i32, ShellError> {
    if !cmd.redirects.is_empty() {
        // Better an error than running the command with its output in the wrong place
        return Err(ShellError::Usage(String::from(
            "redirects are not supported yet",
        )));
    }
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
