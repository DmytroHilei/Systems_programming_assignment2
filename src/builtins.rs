// SPDX-License-Identifier: MIT

//! Commands the shell runs itself instead of starting a program.
//!
//!   exec (run_single / start_piped)
//!     is_builtin(name)? -- no  --> spawn a child process
//!                       -- yes --> run_builtin --> match name --> cd / ls / exit / ...
//!                                                   Ok(code) -> $?,  Err -> report -> $?
//!
//! Why builtins: they must change the shell itself (cd its folder, export its variables,
//! exit stops it); a child process could only change its own copy. ls and pwd would work
//! as programs too; ls is our own because the task asks for it.
//!
//! Each takes its arguments (without the name) and where to write, and returns $?.
//! Output goes to `out`/`err` (&mut dyn Write), not println!, so redirects and pipes work:
//!   ls        out = the terminal
//!   ls > f    out = the file
//!   ls | wc   out = a buffer, which exec turns into a pipe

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

// Calls the builtin named argv[0] and turns its result into $?.
//
//   ["cd", "/tmp"] -> name "cd", args ["/tmp"] -> cd(..) -> Ok(0)                 -> $? = 0
//   ["cd", "/no"]  -> name "cd", args ["/no"]  -> cd(..) -> Err -> report to err  -> $? = 1
//                     "rshell: cd: /no: No such file or directory (os error 2)"
//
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

// cd [dir]: changes the shell's current folder.
//
//   cd         -> $HOME                 -> set_current_dir -> $? = 0
//   cd /tmp    -> "/tmp"                -> set_current_dir -> $? = 0
//   cd /no     -> set_current_dir fails -> "rshell: cd: /no: No such file ..."   $? = 1
//   cd a b     -> "cd: too many arguments"
//
// Must be a builtin: the current folder belongs to a process, so a child changing its
// own folder would not move the shell. `~` is already expanded: cd gets a ready path.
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
//
// Workflow:
//   1. flags: "-la" = "-l -a"      -a: hidden files too     -l: type, size, name
//   2. no path -> "."
//   3. layout:  -l -> Long,   to a terminal -> Row,   to a file or pipe -> Lines
//   4. sort the paths: files are printed first, together, like names in one folder;
//      then each folder with list_dir (a "folder:" header if there are several paths)
//
//   ls            Cargo.toml  src  t.sh          Row: one line, for a person
//   ls | wc -l    3                              Lines: one name per line, countable
//   ls -l         -          6 Cargo.toml        Long: type (d folder, l link, - file),
//                 d       4096 src                     size in bytes, name
//   ls *.rs src   a.rs  b.rs                         files first, as plain names
//                                                    (blank line)
//                 src:                               then each folder with a header
//                 main.rs
//
// A bad path is reported and skipped, the others are still listed (like ls): $? = 1.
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

    // 4. Sort the paths: missing -> error now, file -> `files`, folder -> `folders`
    paths.sort(); // Name order, not argument order, like ls
    let mut status = 0;
    let mut files: Vec<(String, Metadata)> = Vec::new();
    let mut folders: Vec<&str> = Vec::new();
    for path in &paths {
        if Path::new(path).is_dir() {
            folders.push(path);
        } else {
            // symlink_metadata: a link is shown as a link ('l' with -l), not followed
            match fs::symlink_metadata(path) {
                Ok(meta) => files.push((path.to_string(), meta)),
                Err(e) => status = report(&ShellError::Io(format!("ls: {path}"), e), err),
            }
        }
    }
    // Files together, like the names inside one folder
    let mut printed = !files.is_empty();
    print_entries(&files, layout, out).map_err(write_error("ls"))?;
    for folder in folders {
        // Several paths: a "folder:" header, after a blank line if something came before
        if paths.len() > 1 {
            let blank = if printed { "\n" } else { "" };
            writeln!(out, "{blank}{folder}:").map_err(write_error("ls"))?;
        }
        if let Err(e) = list_dir(Path::new(folder), show_hidden, layout, out) {
            status = report(&ShellError::Io(format!("ls: {folder}"), e), err);
        }
        printed = true;
    }
    Ok(status)
}

// One folder -> its names, printed in the layout.
//   read_dir -> skip .hidden (unless -a) -> sort by name -> print_entries
// Returns io::Result: the caller adds the folder to the error message.
fn list_dir(path: &Path, show_hidden: bool, layout: Layout, out: &mut dyn Write) -> io::Result<()> {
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

// exit [code]: stops the shell, but not at once: it only sets shell.exit_code.
//
//   exit 3; echo hi
//     exit        shell.exit_code = Some(3)
//     run_list    sees Some -> break: echo hi does not run
//     main loop   `while exit_code.is_none()` ends -> history saved -> process exits with 3
//
//   exit         -> the last $? (like bash)     exit abc      -> error, $? = 2, keeps running
//   exit 3       -> 3                           exit 3 | cat  -> nothing (runs on a copy)
// Not std::process::exit(): the shell still has to finish cleanly (save the history).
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

// pwd: prints the current folder.      cd /tmp; pwd -> /tmp
// Arguments are ignored (bash's -L/-P are not supported).
fn pwd(out: &mut dyn Write) -> Result<i32, ShellError> {
    let dir = env::current_dir().map_err(|e| ShellError::Io(String::from("pwd"), e))?;
    writeln!(out, "{}", dir.display()).map_err(write_error("pwd"))?;
    Ok(0)
}

// alias: defines or shows aliases (they are replaced in expand::expand_aliases).
//
//   alias ll='ls -l'   argument "ll=ls -l" -> split at the first = -> set_alias(ll, "ls -l")
//   alias              alias la='ls -a'          all, sorted by name
//                      alias ll='ls -l'
//   alias ll           alias ll='ls -l'          one
//   alias nope         "alias: nope: not found"  $? = 1
//
// The quotes are already gone: expansion glued `ll='ls -l'` into one argument "ll=ls -l".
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

// unalias name...: removes aliases.
//   unalias ll     remove_alias -> true             $? = 0
//   unalias nope   "unalias: nope: not found"       $? = 1
//   unalias        usage error
// Stops at the first unknown name.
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

// export: marks variables to be passed to children (see Shell::export).
//
//   export X=1     split at = -> ("X", Some("1")) -> X=1 in vars, X marked
//   export X       ("X", None)                     -> only marks X (value set now or later)
//   export         export X="1"                       everything marked, sorted
//   export 1X=5    "export: '1X=5': not a valid identifier"   $? = 1
//
//   export X=1; sh -c 'echo $X'    -> 1        (with X=1 only, no export: empty line)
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

// unset NAME...: removes variables (see Shell::unset).
//   X=1; unset X; echo $X       empty
//   unset HOME; echo $HOME      empty, and children do not get HOME either
//   unset                       nothing to do, like bash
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
//   sleep 100 &    [1] 12345
//   jobs           [1] Running  sleep 100
// A finished job is removed by reap_jobs before the next prompt, so it is not listed.
fn jobs(shell: &Shell, out: &mut dyn Write) -> Result<i32, ShellError> {
    for job in &shell.jobs {
        writeln!(out, "[{}] Running  {}", job.id, job.command).map_err(write_error("jobs"))?;
    }
    Ok(0)
}

// wait: blocks until every background job has finished, then forgets them.
//
//   sleep 1 & sleep 2 &     jobs = [1: sleep 1, 2: sleep 2]
//   wait                    blocks ~2 s -> jobs = [] -> prompt
//
// Blocking child.wait(), not try_wait like reap_jobs: here waiting is the point.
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
