// SPDX-License-Identifier: MIT

//! AST words -> final strings for exec. Runs right before each pipeline starts.
//!
//!   Command (AST) -> expand_aliases -> expand_word for every word -> Expanded
//!                                       |- only unquoted text: ~ and ., then * ? glob
//!                                       |- $X or $(cmd), no quotes: glued, split at spaces
//!                                       `- with quotes:        parts glued, one argument
//! '$X' is never replaced: the parser already stored it as Quoted text.
//!
//! The whole file on one example (HOME=/home/user, current folder /home/user/proj,
//! files src/main.rs and src/shell.rs, alias ll='ls -l', X="a b", NOPE not set):
//!
//!   N=$X ll ./src src/*.rs "$X" $X $(echo c) $NOPE '$X' > ~/out.txt
//!
//!   ll            -> ls -l                                  expand_aliases
//!   ./src         -> "/home/user/proj/src"                  expand_dot
//!   src/*.rs      -> "src/main.rs" "src/shell.rs"           glob
//!   "$X"          -> "a b"                                  quoted: one argument
//!   $X            -> "a" "b"                                unquoted: split at the space
//!   $(echo c)     -> "c"                                    run_command_sub
//!   $NOPE         -> nothing                                empty, no quotes
//!   '$X'          -> "$X"                                   single quotes: as is
//!   N=$X          -> assignment ("N", "a b")                never split
//!   > ~/out.txt   -> redirect (Out, "/home/user/out.txt")   expand_tilde
//!
//!   argv = ["ls", "-l", "/home/user/proj/src", "src/main.rs", "src/shell.rs", "a b", "a", "b",
//!           "c", "$X"]

use std::env;
use std::fs;
use std::io::{self, Read};
use std::thread;

use crate::ast::{Command, List, RedirectKind, Word, WordPart};
use crate::error::ShellError;
use crate::exec::run_list;
use crate::parser::parse;
use crate::shell::Shell;

// A command ready to run: only plain strings left. What exec.rs gets.
//   `N=1 ls *.rs > out`  ->  assignments [("N", "1")], argv ["ls", "a.rs", "b.rs"],
//                            redirects [(Out, "out")]
#[derive(Debug, PartialEq)]
pub struct Expanded {
    pub assignments: Vec<(String, String)>,
    pub argv: Vec<String>, // argv[0] = command name
    pub redirects: Vec<(RedirectKind, String)>,
}

// Expands a whole command. Called by exec::run_pipeline right before it runs, so in
// `cd src; ls *.rs` the * sees the files of src.
//
// Workflow:
//   1. aliases on the first word
//   2. words         each -> 0, 1 or many strings    ls *.rs $NOPE  -> ls a.rs b.rs
//   3. assignments   each -> exactly one string      X=*.rs keeps the *, X=$(ls) not split
//   4. redirects     each -> must be one string      > *.rs with two matches -> error
pub fn expand_command(cmd: &Command, shell: &Shell) -> Result<Expanded, ShellError> {
    let cmd = expand_aliases(cmd, shell)?;
    let mut argv = Vec::new();
    for word in &cmd.words {
        argv.extend(expand_word(word, shell)?); // One word can become many (*.rs) or none
    }

    // 3. One string even with spaces or a *, like bash
    let mut assignments = Vec::new();
    for (name, value) in &cmd.assignments {
        assignments.push((name.clone(), expand_parts(value, shell)?));
    }

    // 4. Not exactly one string -> "ambiguous redirect"
    let mut redirects = Vec::new();
    for redirect in &cmd.redirects {
        let target = match expand_word(&redirect.target, shell)?.as_slice() {
            [one] => one.clone(),
            _ => return Err(ShellError::Failure(String::from("ambiguous redirect"))),
        };
        redirects.push((redirect.kind, target));
    }

    Ok(Expanded {
        assignments,
        argv,
        redirects,
    })
}

// Replaces the first word while it is an alias. Only the first word and only unquoted,
// like bash: 'ls' skips the alias.
//
// Workflow, in a loop:
//   1. stop if the first word is quoted, already used, or not an alias
//   2. parse the alias text, splice its words in place of the first word
//   3. remember the name in `used`, so `alias ls='ls -a'` or a=b, b=a cannot loop
//
//   alias l=ll, alias ll='ls -l':   l src -> ll src -> ls -l src    (ls: no alias, stop)
//   alias ls='ls -a':               ls -> ls -a    (ls already used: stop, the real ls runs)
// Works on a clone: the parsed AST is only borrowed.
fn expand_aliases(cmd: &Command, shell: &Shell) -> Result<Command, ShellError> {
    let mut cmd = cmd.clone();
    let mut used: Vec<String> = Vec::new();
    while let Some(name) = first_plain_word(&cmd) {
        if used.contains(&name) {
            break;
        }
        let Some(value) = shell.get_alias(&name) else {
            break;
        };
        let alias_cmd = parse_alias(&name, value)?;
        // 2. splice: replace words[0..1] with the alias's words, keep the rest
        cmd.words.splice(0..1, alias_cmd.words);
        cmd.redirects.extend(alias_cmd.redirects); // alias quiet='cmd 2> /dev/null'
        // Assignments in the alias text (`alias x='A=1 cmd'`) are dropped: not supported
        used.push(name);
    }
    Ok(cmd)
}

// The first word, if it is exactly one unquoted part:
//   ls -> Some("ls")     'ls' -> None (quotes skip aliases)     $X -> None     X=1 -> None
// Returns an owned String: the caller changes cmd.words afterwards, which a &str
// pointing into cmd.words would not allow.
fn first_plain_word(cmd: &Command) -> Option<String> {
    match cmd.words.first()?.parts.as_slice() {
        [WordPart::Plain(name)] => Some(name.clone()),
        _ => None,
    }
}

// Parses an alias text with the same grammar as a typed line, so quotes and redirects
// in it work.
//   'ls -l'    -> Ok(Command [ls] [-l])
//   ''         -> Ok(no words): the alias just disappears
//   'ls | wc'  -> Err: only one simple command (| ; && || & would need text splicing)
fn parse_alias(name: &str, value: &str) -> Result<Command, ShellError> {
    let Some(list) = parse(value)? else {
        return Ok(Command {
            assignments: Vec::new(),
            words: Vec::new(),
            redirects: Vec::new(),
        });
    };
    match list.first.commands.as_slice() {
        [cmd] if list.rest.is_empty() && !list.first.background => Ok(cmd.clone()),
        _ => Err(ShellError::Failure(format!(
            "{name}: aliases with | ; && || & are not supported"
        ))),
    }
}

// One word -> zero or more strings.
//   only unquoted text   -> expand_plain (~ . glob)          *.rs    -> a.rs b.rs
//   with quotes          -> parts glued, one argument        "*".rs  -> *.rs
//   $X or $(cmd), no ""  -> parts glued, split at spaces and newlines, like bash
//
//   [Plain("~/x")]              -> ["/home/user/x"]
//   [Quoted("a "), Var("X")]    -> ["a a b"]          quoted: one argument
//   [Var("X")]                  -> ["a", "b"]         $X: split
//   [CommandSub(printf "1\n2")] -> ["1", "2"]         $(...): split the same way
//   [Var("NOPE")]               -> []                 $NOPE: nothing left after the split
//   [Quoted(""), Var("NOPE")]   -> [""]               "$NOPE": one empty argument
fn expand_word(word: &Word, shell: &Shell) -> Result<Vec<String>, ShellError> {
    if let [WordPart::Plain(text)] = word.parts.as_slice() {
        return expand_plain(text, shell);
    }
    let text = expand_parts(word, shell)?;
    // matches!: does p fit the pattern; any(): is it true for some part
    let quoted = word.parts.iter().any(|p| matches!(p, WordPart::Quoted(_)));
    if quoted {
        return Ok(vec![text]);
    }
    // split_whitespace: pieces between runs of spaces, tabs and newlines; "" -> no pieces
    Ok(text.split_whitespace().map(String::from).collect())
}

// Glues the parts of a word into one string, $VARs and $(...)s replaced. No globbing.
//   [Plain("v"), Var("X"), Quoted(".txt")]  with X=1  ->  "v1.txt"
// Used for words with quotes or $, and for assignment values.
fn expand_parts(word: &Word, shell: &Shell) -> Result<String, ShellError> {
    let mut text = String::new();
    for part in &word.parts {
        match part {
            WordPart::Plain(s) | WordPart::Quoted(s) => text.push_str(s),
            WordPart::Var(name) => text.push_str(&lookup_var(name, shell)),
            WordPart::CommandSub(list) => text.push_str(&run_command_sub(list, shell)?),
        }
    }
    Ok(text)
}

// $(cmd) -> what cmd printed, without the newlines at the end (like bash).
// cmd runs on a copy of the shell (like bash's subshell): `$(cd /tmp; X=1)` changes
// nothing here.
//
// Workflow:
//   1. make a pipe; a thread reads it until end of file (more than ~64 KiB of output
//      would block the writer forever if nobody read while cmd runs)
//   2. run the list on a copy whose capture is the pipe's write end: every program and
//      builtin in it writes there instead of the terminal (exec::default_stdout)
//   3. drop the copy: the shell's last write end closes. When the programs have exited
//      too, the thread sees end of file and returns the bytes
//   4. put the folder back (`$(cd /tmp)` must not move the shell), cut the newlines
//
//   $(printf "a\nb\n")  -> pipe gets "a\nb\n" -> "a\nb"
//   $(cd /; pwd)        -> "/"   and the shell is still in its own folder
fn run_command_sub(list: &List, shell: &Shell) -> Result<String, ShellError> {
    let (mut reader, writer) = io::pipe().map_err(|e| ShellError::Io(String::from("$(...)"), e))?;
    // 1. move: the thread owns the read end. It returns the bytes through join()
    let output = thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = reader.read_to_end(&mut bytes); // An error just ends the output early
        bytes
    });

    let cwd = env::current_dir().ok(); // None if the folder was deleted
    let mut copy = shell.subshell();
    copy.capture = Some(writer); // 2.
    run_list(list, &mut copy); // Its $? is the copy's, the shell's $? stays
    drop(copy); // 3. Without this the thread would wait for our write end forever

    if let Some(dir) = cwd {
        let _ = env::set_current_dir(dir); // 4.
    }
    let bytes = output.join().expect("the reader thread does not panic");
    // from_utf8_lossy: output that is not UTF-8 gets a replacement character
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.trim_end_matches('\n').to_string())
}

// Unquoted text -> ~ and . first, then a glob if it has * or ?.
//   ls -> ["ls"]     ~/x -> ["/home/user/x"]     ./a -> ["/home/user/proj/a"]
//   *.rs -> ["a.rs", "b.rs"]     ~/*.txt -> tilde first, then glob in /home/user
fn expand_plain(text: &str, shell: &Shell) -> Result<Vec<String>, ShellError> {
    let text = expand_dot(&expand_tilde(text, shell));
    if text.contains(['*', '?']) {
        glob(&text)
    } else {
        Ok(vec![text])
    }
}

// ~ or ~/x at the start -> $HOME, $HOME/x. Anything else unchanged.
//   ~ -> /home/user     ~/x -> /home/user/x     a~b, ~user -> unchanged
// strip_prefix('~'): Some(rest) if it starts with ~; the guard allows only "" or "/...".
fn expand_tilde(text: &str, shell: &Shell) -> String {
    let rest = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => rest,
        _ => return text.to_string(), // No ~ at the start, or ~user (not supported)
    };
    match shell.get_var("HOME") {
        Some(home) => format!("{home}{rest}"),
        None => text.to_string(), // No $HOME: keep the ~, like bash
    }
}

// . or ./x at the start -> the current folder. Required by the task (bash does not do it).
//   . -> /home/user/proj     ./a.txt -> /home/user/proj/a.txt     .hidden, .. -> unchanged
fn expand_dot(text: &str) -> String {
    let rest = match text.strip_prefix('.') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => rest,
        _ => return text.to_string(),
    };
    match env::current_dir() {
        Ok(cwd) => format!("{}{rest}", cwd.display()),
        Err(_) => text.to_string(), // Current folder was deleted: nothing to expand to
    }
}

// $NAME -> its value, "" if unset.
//   $? -> "0" (last_status)      $! -> "12345" or "" (last_background_pid)
//   $HOME -> "/home/user"        $NOPE -> ""
// unwrap_or_default(): None -> the type's default value, "" for a String.
fn lookup_var(name: &str, shell: &Shell) -> String {
    match name {
        "?" => return shell.last_status.to_string(),
        "!" => {
            return shell
                .last_background_pid
                .map(|pid| pid.to_string())
                .unwrap_or_default();
        }
        _ => {}
    }
    shell.get_var(name).unwrap_or_default() // Unset -> "", like bash
}

// Pattern -> the matching files, sorted. Wildcards only in the last part:
// "src/*.rs" yes, "*/main.rs" no.
//
// Workflow:
//   1. split at the last /     "src/*.rs" -> folder "src/" + pattern "*.rs"
//   2. read_dir the folder, keep matching names (hidden ones only for a ".*" pattern)
//   3. put "src/" back in front, sort
//   4. no match -> the pattern itself, like bash
//
//   src/*.rs -> ["src/main.rs", "src/shell.rs"]       *.zzz -> ["*.zzz"]
fn glob(pattern: &str) -> Result<Vec<String>, ShellError> {
    // 1. "src/*.rs" -> ("src/", "*.rs"); no / -> ("", pattern), read from "."
    let (dir_prefix, file_pattern) = match pattern.rfind('/') {
        Some(i) => (&pattern[..=i], &pattern[i + 1..]),
        None => ("", pattern),
    };
    let dir = if dir_prefix.is_empty() {
        "."
    } else {
        dir_prefix
    };

    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        // No such folder: simply no match
        Err(e)
            if e.kind() == io::ErrorKind::NotFound || e.kind() == io::ErrorKind::NotADirectory =>
        {
            return Ok(vec![pattern.to_string()]);
        }
        // Anything else (permission denied, ...) is reported, not hidden as "no match"
        Err(e) => return Err(ShellError::Io(pattern.to_string(), e)),
    };

    let show_hidden = file_pattern.starts_with('.');
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| ShellError::Io(pattern.to_string(), e))?;
        // A non-UTF-8 name cannot become a String argument: skipped
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') && !show_hidden {
            continue;
        }
        if matches(file_pattern, &name) {
            found.push(format!("{dir_prefix}{name}"));
        }
    }

    if found.is_empty() {
        return Ok(vec![pattern.to_string()]);
    }
    found.sort(); // read_dir gives no order, bash sorts
    Ok(found)
}

// Does name match pattern? * = any run of characters, ? = one character.
//   matches("*.rs", "main.rs") -> true     matches("?.rs", "ab.rs") -> false
fn matches(pattern: &str, name: &str) -> bool {
    // Vec<char>, not bytes: one ? must match one letter, even a multi-byte one like 'ä'
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    match_from(&pattern, &name)
}

// Recursive matcher: looks at the first pattern character and matches the rest.
//   "*.rs" vs "a.rs":  * skips 0 chars -> ".rs" vs "a.rs": '.' != 'a', no
//                      * skips 1 char  -> ".rs" vs ".rs":  equal to the end, yes
// split_first(): Some((first, rest)) or None for an empty slice.
fn match_from(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(), // Pattern used up: the name must be too
        // * takes 0, 1, 2, ... characters; try each until the rest matches
        Some(('*', rest)) => (0..=name.len()).any(|skip| match_from(rest, &name[skip..])),
        // ? takes exactly one character
        Some(('?', rest)) => !name.is_empty() && match_from(rest, &name[1..]),
        // Any other character must be the same
        Some((c, rest)) => name.first() == Some(c) && match_from(rest, &name[1..]),
    }
}
