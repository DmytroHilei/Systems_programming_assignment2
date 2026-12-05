// SPDX-License-Identifier: MIT

//! What one input line looks like after parsing.
//!
//!   ls -l > out.txt && echo "hi $USER" | wc -c ; sleep 5 &
//!   List
//!    ├─ Pipeline [ls -l > out.txt]
//!    ├─ && Pipeline [echo "hi $USER", wc -c]
//!    └─ ;  Pipeline [sleep 5], background

// A line: pipelines joined by ; && || &, run left to right.
#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub first: Pipeline,
    pub rest: Vec<(ChainOp, Pipeline)>, // Each with the operator before it
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ChainOp {
    Seq, // ; or &   always run the next one (& also marks the one before as background)
    And, // &&  run the next one if $? == 0
    Or,  // ||  run the next one if $? != 0
}

// cmd1 | cmd2 | ...  (a single command is a pipeline of one)
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    pub commands: Vec<Command>,
    pub background: bool, // Ended with `&`: start it and do not wait
}

// One simple command, e.g. `NAME=x ls -l 2> err.txt`.
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub assignments: Vec<(String, Word)>, // NAME=value before the command name
    pub words: Vec<Word>,                 // Command name + arguments (can be empty: `NAME=x`)
    pub redirects: Vec<Redirect>,
}

// One argument before expansion. "a"$B'c' is one word with three parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub parts: Vec<WordPart>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WordPart {
    Plain(String),  // Unquoted text: ~ . * are expanded
    Quoted(String), // Text inside '' or "": taken as is
    Var(String),    // $NAME, ${NAME} or $? (unquoted or inside "")
}

// > file, >> file, 2> file, ...
#[derive(Debug, Clone, PartialEq)]
pub struct Redirect {
    pub kind: RedirectKind,
    pub target: Word, // File name, expanded like any other word
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RedirectKind {
    Out,       // >    stdout, truncate
    Append,    // >>   stdout, append
    Err,       // 2>   stderr, truncate
    ErrAppend, // 2>>  stderr, append
    Both,      // &>   stdout and stderr to the same file
}
