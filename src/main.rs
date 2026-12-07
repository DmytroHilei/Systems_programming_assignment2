// SPDX-License-Identifier: MIT

//! Entry point: picks the mode, then runs lines until `exit` or end of input.
//!
//!   rshell               repl        prompt -> readline -> run_line -> prompt -> ...
//!   rshell -c "ls | wc"  run_text    every line -> run_line
//!   rshell script.sh     run_script  read the file -> run_text
//!
//!   run_line:  "ls | wc -l"  -> parser::parse -> List -> exec::run_list -> $?
//!   (each pipeline is expanded just before it runs, in exec)

use std::env;
use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rustyline::error::ReadlineError;
use rustyline::history::DefaultHistory;
use rustyline::{CompletionType, Config, Editor};

use rshell::exec::{reap_jobs, report, run_list};
use rshell::helper::ShellHelper;
use rshell::parser::parse;
use rshell::shell::Shell;

const USAGE: &str = "usage: rshell [-c COMMAND | SCRIPT]";

// Picks the mode from the arguments, runs it, then exits with the shell's code.
//
// Workflow:
//   1. catch Ctrl-C (so it does not kill the shell)
//   2. mode from the arguments (slice patterns: how many there are)
//   3. exit code: `exit N` -> N, else the last $?
//
//   rshell -c 'echo hi; exit 3'   prints hi, process exit code 3
//   rshell a b c                  "usage: rshell [-c COMMAND | SCRIPT]", code 2
fn main() -> ExitCode {
    // 1. Without it the shell still works, Ctrl-C just kills it: warn and go on
    if let Err(e) = install_sigint_handler() {
        eprintln!("rshell: cannot catch Ctrl-C: {e}");
    }

    let mut shell = Shell::new();
    let args: Vec<String> = env::args().collect();
    match args.as_slice() {
        [_] => repl(&mut shell),                                       // rshell
        [_, flag, text] if flag == "-c" => run_text(&mut shell, text), // rshell -c "ls | wc"
        [_, path] => run_script(&mut shell, path),                     // rshell script.sh
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    }

    // 3. Like bash. `as u8` keeps the low 8 bits, as the OS does (exit 256 -> 0)
    let code = shell.exit_code.unwrap_or(shell.last_status);
    ExitCode::from(code as u8)
}

// The interactive loop, with rustyline for editing, history, Tab and colours.
//
// Workflow:
//   1. set up rustyline (Config + Editor + our ShellHelper)
//   2. a person at a terminal? -> load the history, print job messages
//   3. loop until `exit`: reap jobs -> prompt -> read a line -> run_line
//   4. save the history
//
//   ~/proj $ sleep 1 &         [1] 12345
//   ~/proj $ ls | wc -l        3
//   ~/proj $                   [1] Done  sleep 1     (printed by reap_jobs before the prompt)
//   Ctrl-C: drops the line     Ctrl-D: leaves
//
// stdin can also be a pipe (`printf 'ls\n' | rshell`, how the tests run): then rustyline
// prints no prompt and just reads lines, like bash.
fn repl(shell: &mut Shell) {
    // 1. Config: rustyline's settings, builder pattern. List = Tab like bash (common
    //    prefix, then a list), instead of the default Circular (cycles through choices)
    let config = Config::builder()
        .completion_type(CompletionType::List)
        .build();
    // Editor<our helper, history type>: a read_line with arrows, history, Tab, colours.
    // A match, not `?`: repl returns nothing, so print the error and leave
    let mut editor: Editor<ShellHelper, DefaultHistory> = match Editor::with_config(config) {
        Ok(editor) => editor,
        Err(e) => {
            eprintln!("rshell: cannot start the line editor: {e}");
            return;
        }
    };
    editor.set_helper(Some(ShellHelper::new()));

    // 2. is_terminal() = isatty(0): true when a person types, false for a pipe or a file.
    //    Tests then get no history file and no "[1] 12345"
    shell.interactive = io::stdin().is_terminal();
    let history = if shell.interactive {
        history_path()
    } else {
        None
    };
    // &history: borrowed, save_history needs it again. `let _`: no file on the first start
    // (this also hides other read errors: a known simplification)
    if let Some(path) = &history {
        let _ = editor.load_history(path);
    }

    // 3. `exit` sets exit_code -> the loop ends
    while shell.exit_code.is_none() {
        reap_jobs(shell, &mut io::stderr()); // "[1] Done  sleep 5" before the prompt
        // The helper (owned by the editor) cannot see shell.aliases: copy the names in, so
        // a new alias is coloured as a command. helper_mut() is an Option
        if let Some(helper) = editor.helper_mut() {
            helper.set_aliases(shell.alias_names());
        }

        match editor.readline(&prompt(shell)) {
            Ok(line) => {
                if !line.trim().is_empty() {
                    let _ = editor.add_history_entry(line.as_str()); // false = duplicate
                }
                run_line(shell, &line);
            }
            Err(ReadlineError::Interrupted) => {} // Ctrl-C at the prompt: drop the line
            Err(ReadlineError::Eof) => break,     // Ctrl-D or end of piped input
            Err(e) => {
                eprintln!("rshell: cannot read input: {e}");
                break;
            }
        }
    }

    if let Some(path) = &history {
        save_history(&mut editor, path); // 4.
    }
}

// rshell script.sh: reads the file and runs it like typed lines.
//   rshell nofile.sh   "rshell: nofile.sh: No such file or directory ...", code 127
fn run_script(shell: &mut Shell, path: &str) {
    match fs::read_to_string(path) {
        Ok(text) => run_text(shell, &text),
        Err(e) => {
            eprintln!("rshell: {path}: {e}");
            shell.last_status = 127; // bash gives 127 for a script it cannot open
        }
    }
}

// Runs text line by line (for -c and scripts); a newline works like `;`.
//   "cd src\nls"  ->  reap_jobs, run_line("cd src")  ->  reap_jobs, run_line("ls")
fn run_text(shell: &mut Shell, text: &str) {
    for line in text.lines() {
        if shell.exit_code.is_some() {
            break; // `exit` stops the rest
        }
        reap_jobs(shell, &mut io::stderr());
        run_line(shell, line);
    }
}

// Writes the history file, creating its folder (~/.local/state/rshell) first if needed.
fn save_history(editor: &mut Editor<ShellHelper, DefaultHistory>, path: &Path) {
    if let Some(dir) = path.parent()
        && let Err(e) = fs::create_dir_all(dir)
    {
        eprintln!("rshell: cannot create {}: {e}", dir.display());
        return;
    }
    if let Err(e) = editor.save_history(path) {
        eprintln!("rshell: cannot save history to {}: {e}", path.display());
    }
}

// Ctrl-C (SIGINT) handler. Empty on purpose: a caught signal no longer kills the shell.
// `extern "C"`: the kernel calls it like a C function.
extern "C" fn on_sigint(_sig: libc::c_int) {}

// Makes the shell survive Ctrl-C, while the programs it starts still die from it.
//
//   Ctrl-C -> SIGINT to the terminal's foreground group:
//     rshell       has a handler        -> survives, back to the prompt
//     sleep 10     exec reset it to the default -> dies, $? = 130
//
// Why a handler and not SIG_IGN: an ignored signal stays ignored after exec, so
// `sleep 10` could not be stopped. A handler is reset by exec (its code is gone).
// Background jobs are in their own group (exec::spawn), so Ctrl-C does not reach them.
fn install_sigint_handler() -> io::Result<()> {
    // SAFETY: a C call Rust cannot check. Sound: the struct is fully set up (zeroed, then
    // our fields), and the empty handler cannot break anything it interrupts.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        // Function -> function pointer -> the integer type the C struct stores
        action.sa_sigaction = on_sigint as extern "C" fn(libc::c_int) as libc::sighandler_t;
        // SA_RESTART: a read() or wait() hit by Ctrl-C continues instead of failing (EINTR)
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask); // Block no extra signals in the handler
        if libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error()); // errno as an io::Error
        }
    }
    Ok(())
}

// Parses one line and runs it. Errors are printed, they never stop the REPL.
//   "ls | wc -l"   Ok(Some(list)) -> run_list (stores $? itself)
//   "   "          Ok(None)       -> nothing, $? unchanged
//   "ls |"         Err            -> "rshell: syntax error: unexpected end of line", $? = 2
fn run_line(shell: &mut Shell, line: &str) {
    match parse(line) {
        Ok(Some(list)) => {
            run_list(&list, shell);
        }
        Ok(None) => {} // Empty line: nothing ran, $? stays as it was
        Err(e) => shell.last_status = report(&e, &mut io::stderr()), // Syntax error: 2
    }
}

// Prompt text: the current folder, with $HOME shown as ~.
//   /home/user           -> "~ $ "
//   /home/user/proj/src  -> "~/proj/src $ "
//   /tmp                 -> "/tmp $ "
fn prompt(shell: &Shell) -> String {
    let cwd = match env::current_dir() {
        Ok(dir) => dir,
        Err(_) => return String::from("? $ "), // E.g. the folder was deleted under us
    };

    // strip_prefix compares whole path parts: /home/dmy is not a prefix of /home/dmytro
    let shown = match shell.get_var("HOME") {
        Some(home) if !home.is_empty() => match cwd.strip_prefix(&home) {
            Ok(rest) if rest.as_os_str().is_empty() => String::from("~"), // Exactly $HOME
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => cwd.display().to_string(), // Outside $HOME
        },
        _ => cwd.display().to_string(), // No $HOME: full path
    };
    format!("{shown} $ ")
}

// History file path (XDG state folder):
//   XDG_STATE_HOME=/s (absolute)  -> /s/rshell/history
//   not set                       -> ~/.local/state/rshell/history
//   no HOME either                -> None (no history)
// PathBuf, not String: a folder name does not have to be valid UTF-8.
fn history_path() -> Option<PathBuf> {
    let state = match env::var_os("XDG_STATE_HOME") {
        // The XDG spec says to ignore a relative path
        Some(dir) if Path::new(&dir).is_absolute() => PathBuf::from(dir),
        _ => PathBuf::from(env::var_os("HOME")?).join(".local/state"), // ? : no HOME -> None
    };
    Some(state.join("rshell").join("history"))
}
