// SPDX-License-Identifier: MIT

//! What one input line looks like after parsing. Only data, no logic:
//! parser.rs builds it, expand.rs and exec.rs read it.
//!
//!   ls -l > out.txt && echo "hi $USER" | wc -c ; sleep 5 &
//!
//!   List
//!    ├─ first: Pipeline [ls -l > out.txt]
//!    └─ rest:  (And, Pipeline [echo "hi $USER", wc -c])
//!              (Seq, Pipeline [sleep 5], background: true)
//!
//!   Command  echo "hi $USER"  ->  words [Plain("echo")], [Quoted("hi "), Var("USER")]
//!   Nothing is expanded yet: $USER is only a name, * only text.

// The derives:
//   Debug      {:?} printing; assert_eq! uses it to show what differed
//   Clone      .clone() copies a whole tree (expand_aliases changes a copy)
//   PartialEq  == on trees, for assert_eq! in tests/parser_tests.rs
//   Copy       small enums without data: copied like a number, no .clone()

// A line: pipelines joined by ; && ||, run left to right.
//   a && b || c   ->  first = a,  rest = [(And, b), (Or, c)]
// first + rest instead of one Vec: a list is never empty, and the type says so.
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

// cmd1 | cmd2 | ...  (a single command is a pipeline of one).
//   ls | wc -l &   ->  commands [ls, wc -l], background: true
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    pub commands: Vec<Command>,
    pub background: bool, // Ended with `&`: start it and do not wait
}

// One simple command.
//   X=1 ls -l 2> err.txt  ->  assignments [(X, 1)], words [ls, -l], redirects [(Err, err.txt)]
#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    pub assignments: Vec<(String, Word)>, // NAME=value before the command name
    pub words: Vec<Word>,                 // Command name + arguments (can be empty: `NAME=x`)
    pub redirects: Vec<Redirect>,
}

// One argument before expansion, as parts:
//   "a"$B'c'   ->  [Quoted("a"), Var("B"), Quoted("c")]    one word, three parts
// Parts, not one String: expansion must know what was quoted (no globbing) and what was a
// variable. The final strings are made later (Expanded in expand.rs).
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub parts: Vec<WordPart>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WordPart {
    Plain(String),  // Unquoted text: ~ . * are expanded
    Quoted(String), // Text inside '' or "": taken as is
    Var(String),    // $NAME, ${NAME} or $? (unquoted or inside "")
    // $(cmd): run cmd, put its output here. A List inside a Word: the type is recursive,
    // which is fine because the Vecs in between put each level on the heap
    CommandSub(List),
}

// > file, >> file, 2> file, ...      `> ~/out.txt` -> kind Out, target [Plain("~/out.txt")]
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
