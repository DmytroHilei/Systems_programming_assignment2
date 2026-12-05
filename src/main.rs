// SPDX-License-Identifier: MIT

//! REPL: read a line, run it, repeat.
//!   prompt -> readline -> run_line (parse, then run; each pipeline is expanded just
//!   before it runs) -> next prompt
//! Also runs `rshell -c "line"` and `rshell script.sh`, which makes testing easier.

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
fn main() -> ExitCode {
    // Without it the shell still works, Ctrl-C just kills it: warn and go on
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

    // `exit N` -> N, end of input -> last $?, like bash. `as u8` keeps the low 8 bits,
    // the same as the OS does (exit 256 -> 0).
    let code = shell.exit_code.unwrap_or(shell.last_status);
    ExitCode::from(code as u8)
}

// The interactive loop, with rustyline for editing, history, completion and colours.
// stdin can also be a pipe (`printf 'ls\n' | rshell`, how the tests run): then rustyline
// prints no prompt and just reads lines, like bash does when it is not interactive.
fn repl(shell: &mut Shell) {
    // Tab like bash: complete the common part, a second Tab lists all choices
    let config = Config::builder()
        .completion_type(CompletionType::List)
        .build();
    let mut editor: Editor<ShellHelper, DefaultHistory> = match Editor::with_config(config) {
        Ok(editor) => editor,
        Err(e) => {
            eprintln!("rshell: cannot start the line editor: {e}");
            return;
        }
    };
    editor.set_helper(Some(ShellHelper::new()));

    // History and job messages only for a person at a terminal: piped test input should
    // not end up in the history, and tests should not see "[1] 12345"
    shell.interactive = io::stdin().is_terminal();
    let history = if shell.interactive {
        history_path()
    } else {
        None
    };
    if let Some(path) = &history {
        let _ = editor.load_history(path); // No file yet on the first start: not an error
    }

    while shell.exit_code.is_none() {
        reap_jobs(shell, &mut io::stderr()); // "[1] Done  sleep 5" before the prompt
        // The helper colours alias names as known commands, so give it the current ones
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
        save_history(&mut editor, path);
    }
}

// rshell script.sh: reads the file and runs it like typed lines.
fn run_script(shell: &mut Shell, path: &str) {
    match fs::read_to_string(path) {
        Ok(text) => run_text(shell, &text),
        Err(e) => {
            eprintln!("rshell: {path}: {e}");
            shell.last_status = 127; // bash gives 127 for a script it cannot open
        }
    }
}

// Runs text line by line (for -c and scripts). Each line is parsed on its own, so a
// newline separates commands like `;` does.
fn run_text(shell: &mut Shell, text: &str) {
    for line in text.lines() {
        if shell.exit_code.is_some() {
            break; // `exit` stops the rest
        }
        reap_jobs(shell, &mut io::stderr());
        run_line(shell, line);
    }
}

// Writes the history file, creating ~/.local/state/rshell first if needed.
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

// Signal handler for SIGINT (Ctrl-C). Empty on purpose: a caught signal no longer kills
// the shell, and there is nothing else to do. `extern "C"`: the kernel calls it like a C
// function.
extern "C" fn on_sigint(_sig: libc::c_int) {}

// Makes the shell survive Ctrl-C, while the programs it starts still die from it.
// Ctrl-C sends SIGINT to every process in the terminal's foreground group: the shell and
// the program it is waiting for. Why a handler and not SIG_IGN:
//   SIG_IGN   is inherited through exec, so `sleep 10` could not be stopped with Ctrl-C
//   handler   is reset to the default by exec (the handler's code is gone in the new
//             program), so children die as usual and only the shell survives
fn install_sigint_handler() -> io::Result<()> {
    // SAFETY: sigaction is a C call, so Rust cannot check it. It is sound here because the
    // struct is fully set up (zeroed, then the fields we need), and the handler is empty,
    // so it cannot break anything when it interrupts the program at a random point.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        // Function -> function pointer -> the integer type the C struct stores
        action.sa_sigaction = on_sigint as extern "C" fn(libc::c_int) as libc::sighandler_t;
        // SA_RESTART: a read() or wait() interrupted by Ctrl-C continues, instead of
        // failing with EINTR
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask); // Block no extra signals in the handler
        if libc::sigaction(libc::SIGINT, &action, std::ptr::null_mut()) != 0 {
            return Err(io::Error::last_os_error()); // errno as an io::Error
        }
    }
    Ok(())
}

// Parses one line and runs it. run_list stores $? itself.
// Errors are printed here or below; they never stop the REPL.
fn run_line(shell: &mut Shell, line: &str) {
    match parse(line) {
        Ok(Some(list)) => {
            run_list(&list, shell);
        }
        Ok(None) => {} // Empty line: nothing ran, $? stays as it was
        Err(e) => shell.last_status = report(&e, &mut io::stderr()), // Syntax error: 2
    }
}

// Prompt text: current folder with $HOME shown as ~, e.g. "~/dir $ ".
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

// History file in the XDG state folder: $XDG_STATE_HOME/rshell/history, or
// ~/.local/state/rshell/history when it is not set. None if there is no $HOME either.
// OsString/PathBuf all the way: a folder name does not have to be valid UTF-8.
fn history_path() -> Option<PathBuf> {
    let state = match env::var_os("XDG_STATE_HOME") {
        // The XDG spec says to ignore a relative path
        Some(dir) if Path::new(&dir).is_absolute() => PathBuf::from(dir),
        _ => PathBuf::from(env::var_os("HOME")?).join(".local/state"), // ? : no HOME -> None
    };
    Some(state.join("rshell").join("history"))
}
