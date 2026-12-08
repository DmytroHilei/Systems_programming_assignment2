// SPDX-License-Identifier: MIT

//! Runs the AST: the engine of the shell.
//!
//!   run_list               ; && ||   uses $? to decide if the next pipeline runs
//!    `- run_pipeline       expands the commands, then picks how to run them
//!        |- run_single     one command   builtin in the shell, or a child + wait
//!        |- run_piped      a | b | c     start_piped, then wait for all
//!        `- run_background ... &         start_piped, no wait, kept in shell.jobs
//!   reap_jobs              before every prompt: collects background jobs that ended
//!
//! Two kinds of commands:
//!   builtin (cd, export, ls, ...)  a Rust function run inside the shell: it must change it
//!   program (grep, wc, ...)        a child process: spawn (fork + exec), then wait

use std::env;
use std::fs::{File, OpenOptions};
use std::io::{self, IsTerminal, PipeWriter, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command as Process, ExitStatus, Stdio};
use std::thread;

use crate::ast::{ChainOp, List, Pipeline, RedirectKind};
use crate::builtins::{is_builtin, run_builtin};
use crate::error::ShellError;
use crate::expand::{Expanded, expand_command};
use crate::shell::Shell;

// What start_piped returns.
struct Started {
    // Programs still running, each with its name for error messages
    children: Vec<(String, Child)>,
    // Some(status) if the last command already finished (a builtin, or a program that
    // could not start). None if the last command is a running program.
    last_status: Option<i32>,
}

// Where a command's stdout and stderr go, after the redirects are opened.
struct Redirections {
    stdout: Option<File>, // None = the default (terminal, or the pipe)
    stderr: Option<File>,
}

// Runs a whole line, returns the final $? (also kept in shell.last_status).
// $? = exit code of the last pipeline that ran: 0 = success, anything else = failure.
//
// Workflow:
//   1. the first pipeline always runs (there is no operator before it)
//   2. every next one comes with the operator before it, which looks at $?:
//        ;  &    always        (& already made the pipeline before it background)
//        &&      if $? == 0
//        ||      if $? != 0
//   3. a skipped pipeline does not change $?
//
// Example: false && echo A || echo B ; echo C       prints B, C (like bash)
//   false        runs       $? = 1
//   && echo A    skipped    $? stays 1
//   || echo B    runs       prints B, $? = 0
//   ;  echo C    runs       prints C, $? = 0
pub fn run_list(list: &List, shell: &mut Shell) -> i32 {
    // $? is stored after every pipeline: `false; echo $?` prints 1
    shell.last_status = run_pipeline(&list.first, shell);
    for (op, pipeline) in &list.rest {
        if shell.exit_code.is_some() {
            break; // `exit 3; echo hi`: exit stops the rest of the line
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

// One pipeline -> its $? (the last command's status).
//
// Workflow:
//   1. expand every command (*, $X, ~, aliases) right before it runs:
//      in `cd src; ls *.rs` the * already sees the files in src
//   2. pick how to run it
//   3. an error is printed here and becomes a code: `nosuchcmd; echo hi` still prints hi
//
//   Pipeline -> expand -> ends with &   -> run_background   sleep 5 &
//                         one command   -> run_single       ls -l
//                         2+ commands   -> run_piped        ls | wc -l
fn run_pipeline(pipeline: &Pipeline, shell: &mut Shell) -> i32 {
    // collect() into Result: the first error stops it, like ? inside a loop
    let cmds: Result<Vec<Expanded>, ShellError> = pipeline
        .commands
        .iter()
        .map(|cmd| expand_command(cmd, shell))
        .collect();
    let result = match cmds {
        Ok(cmds) if pipeline.background => run_background(&cmds, shell),
        Ok(cmds) => match cmds.as_slice() {
            [cmd] => run_single(cmd, shell), // Exactly one command
            _ => run_piped(&cmds, shell),
        },
        Err(e) => Err(e),
    };
    match result {
        Ok(status) => status,
        Err(e) => report(&e, &mut io::stderr()),
    }
}

// One command, no pipes.
//
// Workflow:
//   1. open the redirect files (one cannot be opened -> nothing runs)
//   2. no command name  -> the assignments become shell variables
//   3. builtin          -> runs inside the shell, may change it (&mut Shell)
//   4. program          -> child process with the files as stdout/stderr, wait for it
//
//   X=5                    -> set_var X=5                                 $? = 0
//   cd /tmp                -> builtin, the shell's folder changes         $? = 0
//   grep fn main.rs > f    -> open f -> spawn grep (stdout = f) -> wait   $? = grep's code
fn run_single(cmd: &Expanded, shell: &mut Shell) -> Result<i32, ShellError> {
    let redirs = open_redirects(&cmd.redirects)?; // `> f` alone just creates f
    // let-else: an empty argv runs the else block, which must return
    let Some(name) = cmd.argv.first() else {
        for (name, value) in &cmd.assignments {
            shell.set_var(name, value);
        }
        return Ok(0);
    };
    if is_builtin(name) {
        return Ok(run_builtin_to(&cmd.argv, shell, redirs, None));
    }
    // The child gets the file itself as stdout/stderr and writes into it, not the shell.
    //   None -> the terminal (or the $(...) pipe),  Some(file) -> Stdio::from(file)
    let stdout = match redirs.stdout {
        Some(file) => Stdio::from(file),
        None => default_stdout(shell)?,
    };
    let stderr = redirs.stderr.map_or(Stdio::inherit(), Stdio::from);
    // Why a child: grep is another program, and exec (the only way to run one) replaces
    // the calling process. So spawn forks a copy of the shell and execs grep in the copy;
    // the shell stays alive. Child is the handle used to wait for it.
    // stdin = terminal; false = not background (Ctrl-C reaches it). Not found -> Err, 127
    let mut child = spawn(cmd, Stdio::inherit(), stdout, stderr, false, shell)?;
    wait_child(&mut child, name)
}

// Runs a builtin, choosing where its output goes. A builtin is a function, not a process,
// so it has no file descriptors: it writes into a `&mut dyn Write`.
//
//   ls > f     -> the file
//   ls | wc    -> a buffer (Vec<u8>); start_piped passes it on into a pipe
//   $(ls)      -> the $(...) pipe (shell.capture)
//   ls         -> the terminal (ls is told so: names in a row, not one per line)
fn run_builtin_to(
    argv: &[String],
    shell: &mut Shell,
    redirs: Redirections,
    buffer: Option<&mut Vec<u8>>,
) -> i32 {
    // Box<dyn Write>: File and Stderr are different types, a Box holds either one
    let mut err: Box<dyn Write> = match redirs.stderr {
        Some(file) => Box::new(file),
        None => Box::new(io::stderr()),
    };
    // Inside $(...): an own handle to the pipe. A clone, not a borrow of shell.capture,
    // because run_builtin below also needs &mut shell
    let capture = shell.capture.as_ref().map(PipeWriter::try_clone);
    // The last argument of run_builtin: is the output a terminal (for ls)
    match (redirs.stdout, buffer, capture) {
        (Some(mut file), _, _) => run_builtin(argv, shell, &mut file, &mut err, false),
        (None, Some(buffer), _) => run_builtin(argv, shell, buffer, &mut err, false),
        (None, None, Some(Ok(mut pipe))) => run_builtin(argv, shell, &mut pipe, &mut err, false),
        (None, None, Some(Err(e))) => report(&ShellError::Io(argv[0].clone(), e), &mut err),
        (None, None, None) => {
            let mut stdout = io::stdout();
            let tty = stdout.is_terminal(); // Asked first: the call below borrows stdout
            let status = run_builtin(argv, shell, &mut stdout, &mut err, tty);
            let _ = stdout.flush(); // Before the next program writes to the same terminal
            status
        }
    }
}

// Where a program's stdout goes when there is no `>`:
//   normal line   -> inherit(): the shell's own stdout (the terminal)
//   inside $(...) -> a new handle to the capture pipe (each child needs its own; the
//                    child's copy closes when it exits)
//
//   echo hi          -> terminal
//   X=$(echo hi)     -> capture pipe -> run_command_sub reads "hi\n" -> X=hi
fn default_stdout(shell: &Shell) -> Result<Stdio, ShellError> {
    match &shell.capture {
        Some(pipe) => {
            let pipe = pipe
                .try_clone()
                .map_err(|e| ShellError::Io(String::from("$(...)"), e))?;
            Ok(Stdio::from(pipe))
        }
        None => Ok(Stdio::inherit()),
    }
}

// Blocks until a program ends -> its status for $?.
// Waiting also removes the finished process from the system (else: a zombie).
fn wait_child(child: &mut Child, name: &str) -> Result<i32, ShellError> {
    let status = child
        .wait()
        .map_err(|e| ShellError::Io(format!("{name}: wait"), e))?;
    Ok(status_code(status))
}

// a | b | c in the foreground: start all, then wait for all. $? = the last command's.
//
//   ls | grep rs | wc -l
//     start_piped  -> grep and wc run at the same time
//     wait grep, wait wc  (every child, or it stays a zombie)
//     $? = wc's code  (or the builtin's status, if the last command was a builtin)
//
// &Shell: nothing in a pipeline can change the shell, like bash (see run_builtin_isolated).
fn run_piped(cmds: &[Expanded], shell: &Shell) -> Result<i32, ShellError> {
    let started = start_piped(cmds, shell, false)?;
    let mut last_code = 0;
    for (name, mut child) in started.children {
        last_code = wait_child(&mut child, &name)?;
    }
    Ok(started.last_status.unwrap_or(last_code))
}

// Starts every command of a pipeline at once, without waiting (the caller decides:
// run_piped waits, run_background does not).
//
// Workflow, left to right. The read end of each pipe is handed on like a baton
// (next_stdin) to the command after it:
//   1. stdin    = the baton; the first command gets the terminal (nothing if background)
//   2. builtin  -> runs on a copy of the shell state; if not last, its output goes into a
//                  buffer, and feed_pipe turns that into a pipe = the next baton
//   3. program  -> stdout = a new pipe if not last, the screen (or the $(...) pipe) if
//                  last; a redirect wins;
//                  spawn it; the read end of its pipe = the next baton
//   4. a command that cannot start is reported, the others still run (like bash)
//
// Example: ls | grep rs | wc -l        (ls is a builtin in rshell)
//
//   ls -> buffer -> feed_pipe ==pipe1==> grep rs ==pipe2==> wc -l -> screen
//   (in the shell)  (a thread)           child 1            child 2
//
//   returns children = [grep, wc]; the data goes through the kernel, not the shell.
// All start at once: a pipe holds ~64 KiB, and a writer whose reader has not started yet
// would block when it is full.
fn start_piped(cmds: &[Expanded], shell: &Shell, background: bool) -> Result<Started, ShellError> {
    let mut children: Vec<(String, Child)> = Vec::new();
    let mut next_stdin: Option<Stdio> = None; // The baton: read end of the previous pipe
    let mut last_status = None;

    for (i, cmd) in cmds.iter().enumerate() {
        let is_last = i + 1 == cmds.len();
        // 1. take() moves the baton out and leaves None. No baton after the first
        //    command: the one before wrote into a file (`a > f | b`), so read nothing
        let stdin = match next_stdin.take() {
            Some(pipe) => pipe,
            None if i == 0 && !background => Stdio::inherit(),
            None => Stdio::null(),
        };
        last_status = None; // Only the last command's status is kept

        let redirs = match open_redirects(&cmd.redirects) {
            Ok(redirs) => redirs,
            Err(e) => {
                last_status = Some(report(&e, &mut io::stderr()));
                continue; // 4. This command is skipped, the others still run
            }
        };
        let Some(name) = cmd.argv.first() else {
            last_status = Some(0); // `X=1 | cat`: nothing to run
            continue;
        };

        // 2. A builtin does not read stdin, so `stdin` is just dropped here
        if is_builtin(name) {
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

        // 3. Stdio::piped(): Rust makes a pipe; the child writes into it, and the read end
        //    is left in child.stdout
        let default_out = if is_last {
            default_stdout(shell)?
        } else {
            Stdio::piped()
        };
        let stdout = redirs.stdout.map_or(default_out, Stdio::from);
        let stderr = redirs.stderr.map_or(Stdio::inherit(), Stdio::from);
        match spawn(cmd, stdin, stdout, stderr, background, shell) {
            Ok(mut child) => {
                // take(): move the read end out of this Child: the next command owns it
                next_stdin = child.stdout.take().map(Stdio::from);
                children.push((name.clone(), child));
            }
            Err(e) => last_status = Some(report(&e, &mut io::stderr())), // 4. Not found
        }
    }
    Ok(Started {
        children,
        last_status,
    })
}

// A builtin inside a pipe or a background job runs on a copy of the shell state.
// Bash runs such a builtin in a child process (a subshell), so it cannot change the shell:
//   cd /tmp | cat       the shell's folder stays the same
//   exit 3 | cat        the shell keeps running
//   export Q=1 | cat    Q is not set afterwards
//
//   Shell -> subshell() -> copy -> the builtin changes the copy -> copy dropped
//
// The current folder belongs to the process, not to Shell, so it cannot be copied: it is
// saved before and put back after.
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

// Builtin output (bytes in memory) -> a real pipe the next program reads as its stdin.
//
//   buffer -> a thread writes it -> [pipe, ~64 KiB] -> next command's stdin
//
// A thread, so the shell is never blocked: writing more than 64 KiB before the reader has
// started would wait forever. When the thread ends, the write end closes and the reader
// sees end of file.
fn feed_pipe(data: Vec<u8>) -> io::Result<Stdio> {
    let (reader, mut writer) = io::pipe()?;
    // move: the thread takes ownership of data and writer
    thread::spawn(move || {
        let _ = writer.write_all(&data); // Reader exited early (`ls | true`): nothing to do
    });
    Ok(Stdio::from(reader))
}

// `cmd &`: start the pipeline, do not wait, $? = 0 at once (like bash).
//
// Workflow:
//   1. start_piped(background = true): own process group (Ctrl-C does not reach it),
//      stdin = nothing (it must not read from the terminal)
//   2. remember the last pid for $!, and the children in shell.jobs
//   3. interactive: print "[1] 12345" (job number, pid of the last process)
//
//   sleep 5 &  -> started -> jobs = [1: sleep 5] -> "[1] 12345" -> prompt right away
//              ... 5 s later, reap_jobs sees it ended -> "[1] Done  sleep 5"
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
        eprintln!("[{id}] {pid}"); // Only when a person is watching
    }
    Ok(0)
}

// Collects background jobs that have ended. Called before every prompt (and before each
// line of -c or a script).
// A finished child stays a zombie until someone waits for it; try_wait asks without
// blocking (Ok(None) = still running).
//
// Workflow, for each job:
//   a process still runs  -> keep the job
//   all have ended        -> drop it; interactive: "[1] Done  cmd" or "[1] Exit 2  cmd"
//
//   jobs [1: sleep 1, 2: sleep 100]  -- 1 s later -->  "[1] Done  sleep 1"
//   jobs [2: sleep 100]
pub fn reap_jobs(shell: &mut Shell, err: &mut dyn Write) {
    // Copied out first: while the closure borrows shell.jobs, shell cannot be read whole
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

// Builds a std::process::Command and starts it (fork + exec) -> the Child.
//
// Workflow:
//   1. argv -> name + args         ["grep", "fn", "main.rs"] -> grep, [fn, main.rs]
//   2. environment                 inherited - unset + exported + `X=1` before the command
//   3. stdin, stdout, stderr       given by the caller: terminal, file or pipe
//   4. background                  its own process group: Ctrl-C no longer reaches it
//   5. spawn                       not found -> 127, not executable -> 126 (spawn_error)
// A name without '/' is searched in $PATH by Command itself.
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
    // 2. In this order, a later step wins for the same name:
    //   inherited    a child gets the shell's whole environment by default
    //   env_remove   `unset HOME`: the child must not see it either
    //   exported     `unset HOME; export HOME=/x` gives HOME=/x (comes after env_remove)
    //   assignments  `X=1 cmd`: only for this one command
    for removed in shell.removed_vars() {
        process.env_remove(removed);
    }
    process
        .args(args) // Each argument as is: no splitting or globbing by the OS
        .envs(shell.exported_vars())
        .envs(cmd.assignments.clone())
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

// Opens the redirect files, before the command starts.
//
//   >  f    stdout, emptied          2>  f    stderr, emptied
//   >> f    stdout, appended         2>> f    stderr, appended
//   &> f    stdout and stderr into one file
//
//   ls > a > b    -> creates a, then b -> stdout = b   (the last one wins, like bash)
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
                // One open file, two handles: they share the write position, so the
                // lines do not overwrite each other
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

// ExitStatus -> number for $?, like bash:
//   exit(3)              -> 3
//   killed by signal N   -> 128 + N     (Ctrl-C = signal 2 -> 130, kill -9 -> 137)
pub fn status_code(status: ExitStatus) -> i32 {
    match status.code() {
        Some(code) => code,
        // No code means a signal ended it (ExitStatusExt::signal is Unix only)
        None => 128 + status.signal().unwrap_or(0),
    }
}

// Prints a ShellError as "rshell: ..." and returns its status. Every error from running
// a line goes through here; main.rs prints its own few startup and history errors.
pub fn report(err: &ShellError, stderr: &mut dyn Write) -> i32 {
    // If even stderr fails there is nowhere left to complain, so the result is ignored
    let _ = writeln!(stderr, "rshell: {err}");
    err.status()
}
