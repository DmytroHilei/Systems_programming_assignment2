// SPDX-License-Identifier: MIT

//! Commands the shell runs itself instead of starting a program.
//! Each takes its arguments (without the name) and where to write, and returns $?.
//! Output goes to `out`/`err`, not println!, so redirects and pipes work for them too.

use std::env;
use std::fs::{self, Metadata};
use std::io::{self, Write};
use std::path::Path;

use crate::error::ShellError;
use crate::exec::report;
use crate::shell::Shell;

pub const BUILTINS: &[&str] = &["alias", "cd", "exit", "export", "ls", "unalias"];

pub fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name)
}

// Calls the builtin named argv[0]. Errors are printed to `err` here.
pub fn run_builtin(
    argv: &[String],
    shell: &mut Shell,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    // Name and the rest; an empty argv has no command, so nothing to do
    let Some((name, args)) = argv.split_first() else {
        return 0;
    };

    let result = match name.as_str() {
        "cd" => cd(args, shell),
        "ls" => ls(args, out, err),
        "exit" => exit(args, shell),
        "alias" => alias(args, shell, out),
        "unalias" => unalias(args, shell),
        "export" => export(args, shell),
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

// ls [-a] [-l] [path...]: our own listing with read_dir, not /bin/ls.
// A bad path is reported and skipped, the others are still listed (like ls).
fn ls(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> Result<i32, ShellError> {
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

    let mut status = 0;
    for (i, path) in paths.iter().enumerate() {
        // Several paths: a "path:" header each, blank line between them
        if paths.len() > 1 {
            let blank = if i > 0 { "\n" } else { "" };
            writeln!(out, "{blank}{path}:").map_err(|e| ShellError::Io(String::from("ls"), e))?;
        }
        if let Err(e) = list_dir(Path::new(path), show_hidden, long, out) {
            status = report(&ShellError::Io(format!("ls: {path}"), e), err);
        }
    }
    Ok(status)
}

// Prints one folder, sorted by name. Hidden files only with -a.
// A file instead of a folder is printed by itself, like ls does.
// Returns io::Result: the caller adds the path to the error message.
fn list_dir(path: &Path, show_hidden: bool, long: bool, out: &mut dyn Write) -> io::Result<()> {
    if !path.is_dir() {
        let meta = fs::symlink_metadata(path)?; // Also the "No such file" error for a bad path
        return print_entries(&[(path.display().to_string(), meta)], long, out);
    }

    let mut entries: Vec<(String, Metadata)> = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned(); // Bad UTF-8 -> '?'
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
    print_entries(&entries, long, out)
}

// Short: names on one line, two spaces apart. Long (-l): type, size, name per line.
fn print_entries(
    entries: &[(String, Metadata)],
    long: bool,
    out: &mut dyn Write,
) -> io::Result<()> {
    if long {
        for (name, meta) in entries {
            writeln!(out, "{} {:>10} {name}", type_char(meta), meta.len())?;
        }
    } else if !entries.is_empty() {
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        writeln!(out, "{}", names.join("  "))?;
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

// alias               list all
// alias name          show one
// alias name=value    define
fn alias(args: &[String], shell: &mut Shell, out: &mut dyn Write) -> Result<i32, ShellError> {
    todo!()
}

// unalias name...
fn unalias(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}

// export NAME[=value]...
fn export(args: &[String], shell: &mut Shell) -> Result<i32, ShellError> {
    todo!()
}
