// SPDX-License-Identifier: MIT

//! Runs the AST.
//!   run_list      ; && || & using $?
//!   run_pipeline  one command, or several joined by pipes
//!   run_single    builtin in the shell process, or spawn a child
//!   run_piped     several commands, each stdout connected to the next stdin
//! Builtins must run in the shell itself: `cd` or `export` in a child changes nothing.

use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command as Process, ExitStatus, Stdio};
use std::thread;

use crate::ast::{ChainOp, List, Pipeline, RedirectKind};
use crate::builtins::{is_builtin, run_builtin};
use crate::error::ShellError;
use crate::expand::{Expanded, expand_command};
use crate::shell::Shell;

// What start_piped returns: the children that are running, and the last command's status
// if it is already known.
struct Started {
    // Programs still running, each with its name for error messages
    children: Vec<(String, Child)>,
    // Some(status) if the last command has already finished: a builtin, or a program that
    // could not start. None if the last command is a running program.
    last_status: Option<i32>,
}

// Where a command's stdout and stderr go, after the redirects are opened.
struct Redirections {
    stdout: Option<File>, // None = the default (terminal, or the pipe)
    stderr: Option<File>,
}

// Runs a whole line, stores and returns the final $?.
//   a ; b    b always runs
//   a && b   b runs only if a succeeded ($? == 0)
//   a || b   b runs only if a failed ($? != 0)
//   a & b    a starts in the background, b runs right away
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
    // Expanded just before running: in `cd src; ls *.rs` the * sees the new folder.
    // collect() into Result: the first error stops it, like ? inside a loop
    let cmds: Result<Vec<Expanded>, ShellError> = pipeline
        .commands
        .iter()
        .map(|cmd| expand_command(cmd, shell))
        .collect();
    let result = match cmds {
        Ok(cmds) if pipeline.background => run_background(&cmds, shell),
        Ok(cmds) => match cmds.as_slice() {
            [cmd] => run_single(cmd, shell),
            _ => run_piped(&cmds, shell),
        },
        Err(e) => Err(e),
    };
    match result {
        Ok(status) => status,
        Err(e) => report(&e, &mut io::stderr()),
    }
}

// No pipes: a builtin, a bare `NAME=value`, or an external program.
fn run_single(cmd: &Expanded, shell: &mut Shell) -> Result<i32, ShellError> {
    let redirs = open_redirects(&cmd.redirects)?; // `> f` alone just creates f, like bash
    let Some(name) = cmd.argv.first() else {
        // Only assignments (`X=1 Y=2`): they become shell variables
        for (name, value) in &cmd.assignments {
            shell.set_var(name, value);
        }
        return Ok(0);
    };
    if is_builtin(name) {
        return Ok(run_builtin_to(&cmd.argv, shell, redirs, None));
    }
    let stdout = redirs.stdout.map_or(Stdio::inherit(), Stdio::from);
    let stderr = redirs.stderr.map_or(Stdio::inherit(), Stdio::from);
    let mut child = spawn(cmd, Stdio::inherit(), stdout, stderr, false, shell)?;
    wait_child(&mut child, name)
}

// Runs a builtin. Its stdout goes to the redirect file if there is one, else into
// `buffer` (inside a pipeline), else to the terminal.
fn run_builtin_to(
    argv: &[String],
    shell: &mut Shell,
    redirs: Redirections,
    buffer: Option<&mut Vec<u8>>,
) -> i32 {
    // Box<dyn Write>: a File and Stderr are different types, and a Box can hold either
    // one behind the same Write interface
    let mut err: Box<dyn Write> = match redirs.stderr {
        Some(file) => Box::new(file),
        None => Box::new(io::stderr()),
    };
    // The last argument of run_builtin says whether the output is a terminal (for ls)
    match (redirs.stdout, buffer) {
        (Some(mut file), _) => run_builtin(argv, shell, &mut file, &mut err, false),
        (None, Some(buffer)) => run_builtin(argv, shell, buffer, &mut err, false),
        (None, None) => {
            let mut stdout = io::stdout();
            let tty = stdout.is_terminal(); // Asked first: the call below borrows stdout
            let status = run_builtin(argv, shell, &mut stdout, &mut err, tty);
            let _ = stdout.flush(); // Before the next program writes to the same terminal
            status
        }
    }
}

// Waits for a program to finish and returns its status for $?.
fn wait_child(child: &mut Child, name: &str) -> Result<i32, ShellError> {
    let status = child
        .wait()
        .map_err(|e| ShellError::Io(format!("{name}: wait"), e))?;
    Ok(status_code(status))
}

// Several commands: each stdout becomes the next command's stdin.
//   external -> external   the child's stdout pipe is passed straight to the next child,
//                          so the data never goes through the shell
//   builtin -> anything    the builtin writes into a buffer, a thread feeds it into a pipe
// All children run at the same time; the shell waits for all of them at the end.
// `shell` is only borrowed (&Shell): nothing in a pipeline can change the shell, the same
// as in bash (see run_builtin_isolated).
fn run_piped(cmds: &[Expanded], shell: &Shell) -> Result<i32, ShellError> {
    let started = start_piped(cmds, shell, false)?;
    // Wait for every child, else they stay as zombies (see reap_jobs)
    let mut last_code = 0;
    for (name, mut child) in started.children {
        last_code = wait_child(&mut child, &name)?;
    }
    // The pipeline's $? is the last command's: known already if it was a builtin or could
    // not start, otherwise it is the last child waited for
    Ok(started.last_status.unwrap_or(last_code))
}

// Starts every command of a pipeline, without waiting.
// `background`: the children get their own process group (see spawn).
fn start_piped(cmds: &[Expanded], shell: &Shell, background: bool) -> Result<Started, ShellError> {
    let mut children: Vec<(String, Child)> = Vec::new();
    let mut next_stdin: Option<Stdio> = None; // Read end of the pipe from the previous command
    let mut last_status = None;

    for (i, cmd) in cmds.iter().enumerate() {
        let is_last = i + 1 == cmds.len();
        // First command: the terminal (or nothing in the background). Later ones: the
        // pipe, or nothing if the previous command had no output pipe (`a > f | b`)
        let stdin = match next_stdin.take() {
            Some(pipe) => pipe,
            None if i == 0 && !background => Stdio::inherit(),
            None => Stdio::null(),
        };
        last_status = None; // Reset each round: only the last command's status is kept

        let redirs = match open_redirects(&cmd.redirects) {
            Ok(redirs) => redirs,
            Err(e) => {
                last_status = Some(report(&e, &mut io::stderr()));
                continue; // Like bash: this command is skipped, the others still run
            }
        };
        let Some(name) = cmd.argv.first() else {
            last_status = Some(0); // `X=1 | cat`: nothing to run
            continue;
        };

        if is_builtin(name) {
            // A builtin does not read stdin, so `stdin` is just dropped here
            if is_last {
                last_status = Some(run_builtin_isolated(&cmd.argv, shell, redirs, None));
            } else {
                let mut buffer: Vec<u8> = Vec::new(); // Vec<u8> implements Write
                let status = run_builtin_isolated(&cmd.argv, shell, redirs, Some(&mut buffer));
                last_status = Some(status);
                next_stdin = Some(feed_pipe(buffer).map_err(|e| ShellError::Io(name.clone(), e))?);
            }
            continue;
        }

        let default_out = if is_last {
            Stdio::inherit()
        } else {
            Stdio::piped()
        };
        let stdout = redirs.stdout.map_or(default_out, Stdio::from);
        let stderr = redirs.stderr.map_or(Stdio::inherit(), Stdio::from);
        match spawn(cmd, stdin, stdout, stderr, background, shell) {
            Ok(mut child) => {
                // take(): move the pipe out of the Child, the next command owns it now
                next_stdin = child.stdout.take().map(Stdio::from);
                children.push((name.clone(), child));
            }
            // Not found: report it and go on, the rest of the pipeline still runs
            Err(e) => last_status = Some(report(&e, &mut io::stderr())),
        }
    }
    Ok(Started {
        children,
        last_status,
    })
}

// Runs a builtin that is part of a pipe or a background job. Bash runs each part of a
// pipeline in a child process (a "subshell"), so `cd /tmp | cat` or `exit | cat` does not
// change the shell itself. Here the builtin gets a copy of the shell state, which is thrown
// away afterwards. The current folder belongs to the whole process and cannot be copied, so
// it is saved before and put back after (for `cd dir | cat`).
fn run_builtin_isolated(
    argv: &[String],
    shell: &Shell,
    redirs: Redirections,
    buffer: Option<&mut Vec<u8>>,
) -> i32 {
    let mut copy = shell.subshell();
    let cwd = env::current_dir().ok(); // None if the folder was deleted: nothing to restore
    let status = run_builtin_to(argv, &mut copy, redirs, buffer);
    if let Some(dir) = cwd {
        let _ = env::set_current_dir(dir);
    }
    status
}

// Builtin output -> the next command's stdin: an OS pipe, filled by a thread. The thread
// matters: a pipe holds only 64 KiB, so writing more before the reader starts would block
// the shell forever.
fn feed_pipe(data: Vec<u8>) -> io::Result<Stdio> {
    let (reader, mut writer) = io::pipe()?;
    // move: the thread takes ownership of data and writer
    thread::spawn(move || {
        let _ = writer.write_all(&data); // Reader exited early (`ls | true`): nothing to do
    }); // The thread ends, writer is dropped, the reader sees end of file
    Ok(Stdio::from(reader))
}

// `cmd &`: start the pipeline and return at once with status 0, like bash.
// In an interactive shell prints "[1] 12345" (job number, pid of the last process).
// The children are kept in shell.jobs; reap_jobs collects them later.
fn run_background(cmds: &[Expanded], shell: &mut Shell) -> Result<i32, ShellError> {
    let children = start_piped(cmds, shell, true)?.children;
    let Some((_, last)) = children.last() else {
        return Ok(0); // No child is running (only builtins, or nothing could start)
    };
    let pid = last.id();
    shell.last_background_pid = Some(pid); // For $!
    let text: Vec<String> = cmds.iter().map(|cmd| cmd.argv.join(" ")).collect();
    let id = shell.add_job(
        children.into_iter().map(|(_, c)| c).collect(),
        text.join(" | "),
    );
    if shell.interactive {
        eprintln!("[{id}] {pid}"); // Like bash: only when a person is watching
    }
    Ok(0)
}

// Collects finished background jobs and, in an interactive shell, prints
// "[1] Done  sleep 5". Called before every prompt and before each line of -c or a script.
// try_wait does not block: Ok(None) means still running. Without this the finished
// children would stay as zombies (dead processes the OS keeps until someone waits).
pub fn reap_jobs(shell: &mut Shell, err: &mut dyn Write) {
    // Copied out first: the closure borrows shell.jobs mutably, and while that borrow
    // lives, `shell` cannot be read as a whole
    let interactive = shell.interactive;
    // retain_mut keeps the jobs for which the closure returns true
    shell.jobs.retain_mut(|job| {
        let mut status = 0;
        for child in &mut job.children {
            match child.try_wait() {
                Ok(None) => return true, // A process still runs: keep the job
                Ok(Some(exit)) => status = status_code(exit), // After the loop: the last one's
                Err(_) => status = 1,    // Cannot ask (should not happen): treat as done
            }
        }
        if interactive {
            let state = if status == 0 {
                String::from("Done")
            } else {
                format!("Exit {status}")
            };
            let _ = writeln!(err, "[{}] {state}  {}", job.id, job.command);
        }
        false
    });
}

// Builds the std::process::Command and starts it. Not found -> CommandNotFound.
// A name without '/' is searched in $PATH by Command itself.
// `background`: process_group(0) puts the child in a new process group. Ctrl-C goes to
// the terminal's foreground group only, so it no longer kills background jobs.
fn spawn(
    cmd: &Expanded,
    stdin: Stdio,
    stdout: Stdio,
    stderr: Stdio,
    background: bool,
    shell: &Shell,
) -> Result<Child, ShellError> {
    let Some((name, args)) = cmd.argv.split_first() else {
        return Err(ShellError::Usage(String::from("empty command")));
    };
    let mut process = Process::new(name);
    for removed in shell.removed_vars() {
        process.env_remove(removed); // `unset HOME`: the child must not see it either
    }
    process
        .args(args) // Each argument as is: no splitting or globbing by the OS
        .envs(shell.exported_vars()) // Exported shell variables (after env_remove: they win)
        .envs(cmd.assignments.clone()) // `NAME=value cmd`: only for this command
        .stdin(stdin)
        .stdout(stdout)
        .stderr(stderr);
    if background {
        process.process_group(0); // 0 = a new group, numbered like the child's pid
    }
    process.spawn().map_err(|e| spawn_error(name, e))
}

// Why a program did not start -> the error bash would give.
fn spawn_error(name: &str, e: io::Error) -> ShellError {
    match e.kind() {
        io::ErrorKind::NotFound => ShellError::CommandNotFound(name.to_string()), // 127
        io::ErrorKind::PermissionDenied => ShellError::NotExecutable(name.to_string()), // 126
        _ => ShellError::Io(name.to_string(), e),
    }
}

// Opens the files for > >> 2> 2>> &>. Every file is opened (and created) in order, like
// bash; if a stream is redirected twice, the last one wins.
fn open_redirects(redirects: &[(RedirectKind, String)]) -> Result<Redirections, ShellError> {
    let mut redirs = Redirections {
        stdout: None,
        stderr: None,
    };
    for (kind, path) in redirects {
        match kind {
            RedirectKind::Out => redirs.stdout = Some(open_file(path, false)?),
            RedirectKind::Append => redirs.stdout = Some(open_file(path, true)?),
            RedirectKind::Err => redirs.stderr = Some(open_file(path, false)?),
            RedirectKind::ErrAppend => redirs.stderr = Some(open_file(path, true)?),
            RedirectKind::Both => {
                // One open file, two handles: both streams share the write position, so
                // the lines do not overwrite each other
                let file = open_file(path, false)?;
                let copy = file
                    .try_clone()
                    .map_err(|e| ShellError::Io(path.clone(), e))?;
                redirs.stdout = Some(file);
                redirs.stderr = Some(copy);
            }
        }
    }
    Ok(redirs)
}

// Opens one file for writing, creating it if needed: > empties it, >> appends.
fn open_file(path: &str, append: bool) -> Result<File, ShellError> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .append(append)
        .truncate(!append)
        .open(path)
        .map_err(|e| ShellError::Io(path.to_string(), e))
}

// ExitStatus -> number for $?. Killed by signal N -> 128 + N, like bash.
pub fn status_code(status: ExitStatus) -> i32 {
    match status.code() {
        Some(code) => code, // Normal exit
        // No code means a signal ended it (ExitStatusExt::signal is Unix only)
        None => 128 + status.signal().unwrap_or(0),
    }
}

// Prints a ShellError with the "rshell: " prefix and returns its status. Every error from
// running a line goes through here; main.rs prints its own few startup and history errors.
pub fn report(err: &ShellError, stderr: &mut dyn Write) -> i32 {
    // If even stderr fails there is nowhere left to complain, so the result is ignored
    let _ = writeln!(stderr, "rshell: {err}");
    err.status()
}
