// SPDX-License-Identifier: MIT

//! Commands the shell runs itself instead of starting a program.
//! Each takes its arguments (without the name) and where to write, and returns $?.
//! Output goes to `out`/`err`, not println!, so redirects and pipes work for them too.

use std::env;
use std::fs::{self, Metadata};
use std::io::{self, Write};
use std::path::Path;

use crate::error::ShellError;
use crate::exec::{report, status_code};
use crate::shell::{Shell, is_valid_name};

// Every builtin name. The rustyline helper also uses this list for completion.
pub const BUILTINS: &[&str] = &[
    "alias", "cd", "exit", "export", "jobs", "ls", "pwd", "unalias", "unset", "wait",
];

// True if `name` runs inside the shell instead of as a program.
pub fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name)
}

// How ls prints names.
#[derive(Clone, Copy)]
enum Layout {
    Row,   // Names on one line, two spaces apart (to a terminal, like ls)
    Lines, // One name per line (to a pipe or file, like ls: `ls | wc -l` counts files)
    Long,  // -l: type, size, name per line
}

// Calls the builtin named argv[0]. Errors are printed to `err` here.
// `to_terminal`: whether `out` is the terminal; only ls cares (see Layout).
pub fn run_builtin(
    argv: &[String],
    shell: &mut Shell,
    out: &mut dyn Write,
    err: &mut dyn Write,
    to_terminal: bool,
) -> i32 {
    // Name and the rest; an empty argv has no command, so nothing to do
    let Some((name, args)) = argv.split_first() else {
        return 0;
    };

    let result = match name.as_str() {
        "cd" => cd(args, shell),
        "ls" => ls(args, out, err, to_terminal),
        "exit" => exit(args, shell),
        "pwd" => pwd(out),
        "alias" => alias(args, shell, out),
        "unalias" => unalias(args, shell),
        "export" => export(args, shell, out),
        "jobs" => jobs(shell, out),
        "unset" => unset(args, shell),
        "wait" => wait(shell),
        _ => Err(ShellError::CommandNotFound(name.clone())), // Caller should check is_builtin
    };

    match result {
        Ok(status) => status,
        Err(e) => report(&e, err),
    }
}

// cd [dir]: no argument -> $HOME.
// Must be a builtin: a child changing its own folder would not move the shell.
fn cd(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    let dir = match args {
        [] => shell
            .get_var("HOME")
            .ok_or_else(|| ShellError::Usage(String::from("cd: HOME not set")))?,
        [dir] => dir.clone(),
        _ => return Err(ShellError::Usage(String::from("cd: too many arguments"))),
    };
    env::set_current_dir(&dir).map_err(|e| ShellError::Io(format!("cd: {dir}"), e))?;
    Ok(0)
}

// For map_err on writes: io::Error -> ShellError::Io with the builtin's name.
// Returns a closure; `+ '_` says the closure borrows `name`, so it cannot outlive it.
fn write_error(name: &str) -> impl FnOnce(io::Error) -> ShellError + '_ {
    move |e| ShellError::Io(name.to_string(), e)
}

// ls [-a] [-l] [path...]: our own listing with read_dir, not /bin/ls.
// A bad path is reported and skipped, the others are still listed (like ls).
fn ls(
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
    to_terminal: bool,
) -> Result<i32, ShellError> {
    let mut show_hidden = false; // -a
    let mut long = false; // -l
    let mut paths: Vec<&str> = Vec::new();

    // "-la" is the same as "-l -a"; a lone "-" is taken as a path
    for arg in args {
        match arg.strip_prefix('-') {
            Some(flags) if !flags.is_empty() => {
                for flag in flags.chars() {
                    match flag {
                        'a' => show_hidden = true,
                        'l' => long = true,
                        _ => {
                            return Err(ShellError::Usage(format!(
                                "ls: invalid option -- '{flag}'"
                            )));
                        }
                    }
                }
            }
            _ => paths.push(arg),
        }
    }
    if paths.is_empty() {
        paths.push("."); // No path: the current folder
    }
    let layout = match (long, to_terminal) {
        (true, _) => Layout::Long,
        (false, true) => Layout::Row,
        (false, false) => Layout::Lines,
    };

    let mut status = 0;
    for (i, path) in paths.iter().enumerate() {
        // Several paths: a "path:" header each, blank line between them
        if paths.len() > 1 {
            let blank = if i > 0 { "\n" } else { "" };
            writeln!(out, "{blank}{path}:").map_err(write_error("ls"))?;
        }
        if let Err(e) = list_dir(Path::new(path), show_hidden, layout, out) {
            status = report(&ShellError::Io(format!("ls: {path}"), e), err);
        }
    }
    Ok(status)
}

// Prints one folder, sorted by name. Hidden files only with -a.
// A file instead of a folder is printed by itself, like ls does.
// Returns io::Result: the caller adds the path to the error message.
fn list_dir(path: &Path, show_hidden: bool, layout: Layout, out: &mut dyn Write) -> io::Result<()> {
    if !path.is_dir() {
        let meta = fs::symlink_metadata(path)?; // Also the "No such file" error for a bad path
        return print_entries(&[(path.display().to_string(), meta)], layout, out);
    }

    let mut entries: Vec<(String, Metadata)> = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        // Bytes that are not valid UTF-8 are shown as the replacement character
        let name = entry.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        // The file may be deleted between read_dir and here: skip it (like a gone pid in ptop)
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        entries.push((name, meta));
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0)); // read_dir gives no order
    print_entries(&entries, layout, out)
}

// Prints the names in the given layout.
fn print_entries(
    entries: &[(String, Metadata)],
    layout: Layout,
    out: &mut dyn Write,
) -> io::Result<()> {
    match layout {
        Layout::Long => {
            for (name, meta) in entries {
                writeln!(out, "{} {:>10} {name}", type_char(meta), meta.len())?;
            }
        }
        Layout::Lines => {
            for (name, _) in entries {
                writeln!(out, "{name}")?;
            }
        }
        Layout::Row if !entries.is_empty() => {
            let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
            writeln!(out, "{}", names.join("  "))?;
        }
        Layout::Row => {} // Empty folder: print nothing, not an empty line
    }
    Ok(())
}

// 'd' folder, 'l' symlink, '-' anything else (first letter of ls -l).
fn type_char(meta: &Metadata) -> char {
    let file_type = meta.file_type();
    if file_type.is_dir() {
        'd'
    } else if file_type.is_symlink() {
        'l'
    } else {
        '-'
    }
}

// exit [code]: sets shell.exit_code, the REPL stops after this line.
fn exit(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    // Slice patterns: match on how many arguments there are
    let code = match args {
        [] => shell.last_status, // Plain `exit` keeps the last $?, like bash
        [arg] => arg
            .parse::<i32>()
            .map_err(|_| ShellError::Usage(format!("exit: {arg}: numeric argument required")))?,
        _ => return Err(ShellError::Usage(String::from("exit: too many arguments"))),
    };
    shell.exit_code = Some(code); // main's loop sees this and stops
    Ok(code)
}

// pwd: prints the current folder. Arguments are ignored (bash's -L/-P are not supported).
fn pwd(out: &mut dyn Write) -> Result<i32, ShellError> {
    let dir = env::current_dir().map_err(|e| ShellError::Io(String::from("pwd"), e))?;
    writeln!(out, "{}", dir.display()).map_err(write_error("pwd"))?;
    Ok(0)
}

// alias               list all, sorted
// alias name          show one
// alias name=value    define (expansion already glued `ll='ls -l'` into one argument
//                     "ll=ls -l", so splitting at the first = gives name and text)
// Stops at the first unknown name.
fn alias(args: &[String], shell: &mut Shell, out: &mut dyn Write) -> Result<i32, ShellError> {
    if args.is_empty() {
        for (name, value) in shell.aliases() {
            writeln!(out, "alias {name}='{value}'").map_err(write_error("alias"))?;
        }
        return Ok(0);
    }
    for arg in args {
        match arg.split_once('=') {
            // A name can be almost anything except empty or containing / (like bash)
            Some((name, value)) if !name.is_empty() && !name.contains('/') => {
                shell.set_alias(name, value)
            }
            Some((name, _)) => {
                return Err(ShellError::Failure(format!(
                    "alias: '{name}': invalid alias name"
                )));
            }
            None => match shell.get_alias(arg) {
                Some(value) => {
                    writeln!(out, "alias {arg}='{value}'").map_err(write_error("alias"))?
                }
                None => return Err(ShellError::Failure(format!("alias: {arg}: not found"))),
            },
        }
    }
    Ok(0)
}

// unalias name...: removes aliases. Stops at the first unknown name.
fn unalias(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    if args.is_empty() {
        return Err(ShellError::Usage(String::from(
            "unalias: usage: unalias name...",
        )));
    }
    for name in args {
        if !shell.remove_alias(name) {
            return Err(ShellError::Failure(format!("unalias: {name}: not found")));
        }
    }
    Ok(0)
}

// export               list exported variables, sorted
// export NAME=value    set and export
// export NAME          export an existing variable (or one set later)
fn export(args: &[String], shell: &mut Shell, out: &mut dyn Write) -> Result<i32, ShellError> {
    if args.is_empty() {
        let mut vars = shell.exported_vars();
        vars.sort();
        for (name, value) in vars {
            writeln!(out, "export {name}=\"{value}\"").map_err(write_error("export"))?;
        }
        return Ok(0);
    }
    for arg in args {
        let (name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg.as_str(), None),
        };
        if !is_valid_name(name) {
            return Err(ShellError::Failure(format!(
                "export: '{arg}': not a valid identifier"
            )));
        }
        shell.export(name, value);
    }
    Ok(0)
}

// unset NAME...: removes variables. No arguments: nothing to do, like bash.
fn unset(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    for name in args {
        if !is_valid_name(name) {
            return Err(ShellError::Failure(format!(
                "unset: '{name}': not a valid identifier"
            )));
        }
        shell.unset(name);
    }
    Ok(0)
}

// jobs: lists the background jobs that were not reported as done yet.
fn jobs(shell: &Shell, out: &mut dyn Write) -> Result<i32, ShellError> {
    for job in &shell.jobs {
        writeln!(out, "[{}] Running  {}", job.id, job.command).map_err(write_error("jobs"))?;
    }
    Ok(0)
}

// wait: blocks until every background job has finished, then forgets them.
// Returns the status of the last process waited for (bash returns 0 here).
fn wait(shell: &mut Shell) -> Result<i32, ShellError> {
    let mut status = 0;
    // drain(..) moves the jobs out of the Vec and leaves it empty
    for mut job in shell.jobs.drain(..) {
        for child in &mut job.children {
            status = match child.wait() {
                Ok(exit) => status_code(exit),
                Err(e) => return Err(ShellError::Io(String::from("wait"), e)),
            };
        }
    }
    Ok(status)
}
