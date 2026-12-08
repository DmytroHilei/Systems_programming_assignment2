// SPDX-License-Identifier: MIT

//! Text -> AST, using the pest grammar in shell.pest. Only parses: nothing is expanded
//! or run here.
//!
//!   "ls | wc -l && echo ok"
//!     -> pest (ShellParser::parse)  -> pairs: rule + matched text, nested like the grammar
//!     -> build_* (one per rule)     -> List / Pipeline / Command / Word (ast.rs)
//!     -> exec.rs runs it
//!
//! The `expect`s below cannot fail: the grammar guarantees what each rule contains.

use pest::Parser;
use pest::error::{Error, InputLocation};
use pest::iterators::Pair;
use pest_derive::Parser;

use crate::ast::{ChainOp, Command, List, Pipeline, Redirect, RedirectKind, Word, WordPart};
use crate::error::ShellError;

// pest_derive reads shell.pest at compile time and generates the Rule enum (one variant
// per rule) and ShellParser::parse.
#[derive(Parser)]
#[grammar = "shell.pest"]
struct ShellParser;

// Example: what happens to one line.
//
//   echo "hi $USER" > out.txt && ls *.rs | wc -l &
//
// 1. pest gives a tree of pairs (spaces are silent: no pairs).
//
//   A Pair = one matched rule. It copies nothing, it points into the input line.
//     pair.as_rule()     which rule matched        Rule::word
//     pair.as_str()      the text it matched       "echo"
//     pair.into_inner()  its children, one level   a word -> its plain/quoted/variable parts
//   Pairs (from parse and into_inner) = an iterator over pairs of one level.
//
//   line
//    ├─ list
//    │   ├─ pipeline
//    │   │   └─ command
//    │   │       ├─ word "echo"            (plain)
//    │   │       ├─ word "\"hi $USER\""    (double_quoted: double_text "hi ", variable USER)
//    │   │       └─ redirect               (redirect_op ">", word "out.txt")
//    │   ├─ chain_op "&&"
//    │   ├─ pipeline
//    │   │   ├─ command  (word "ls", word "*.rs")
//    │   │   └─ command  (word "wc", word "-l")
//    │   └─ list_end "&"                   (not chain_op: no pipeline follows it)
//    └─ EOI
//
// 2. The build_* functions below turn the pairs into ast.rs types:
//
//   List
//    ├─ first: Pipeline { background: false }
//    │   └─ Command
//    │       ├─ words:     [Plain("echo")]  [Quoted("hi "), Var("USER")]   <- one word, two parts
//    │       └─ redirects: (Out, [Plain("out.txt")])
//    └─ rest: [(And, Pipeline { background: true })]                       <- & became a flag
//                 ├─ Command  words: [Plain("ls")]  [Plain("*.rs")]
//                 └─ Command  words: [Plain("wc")]  [Plain("-l")]
//
// Nothing is expanded yet: *.rs is still text and $USER only a name. expand.rs does that
// later, one pipeline at a time, right before it runs.

// Public entry point: one line -> its AST.
//
// Workflow:
//   1. pest matches the whole line against the rule `line` (fails -> syntax error)
//   2. find the `list` pair inside `line` (none -> blank line)
//   3. build_list turns it into the AST
//
//   "ls | wc -l"   -> Ok(Some(List))
//   "   "          -> Ok(None)                                       nothing to run
//   "ls |"         -> Err(Parse("unexpected end of line"))           $? = 2
pub fn parse(line: &str) -> Result<Option<List>, ShellError> {
    // 1. map_err: pest's error -> a readable ShellError, `?` returns it
    let mut pairs = ShellParser::parse(Rule::line, line).map_err(|e| syntax_error(line, &e))?;
    // 2. `line` holds an optional list and EOI (EOI is a pair too)
    let list = pairs
        .next()
        .and_then(|line| line.into_inner().find(|pair| pair.as_rule() == Rule::list));
    // 3. Option::map: Some(pair) -> Some(build_list(pair)), None stays None
    Ok(list.map(build_list))
}

// pest's error -> a message for a person. pest names grammar rules ("expected EOI"), so
// show the character where parsing stopped instead, like bash.
//
//   echo 'a        -> "missing closing '"      (checked first, see unclosed_quote)
//   | ls           -> "unexpected '|'"
//   ls |           -> "unexpected end of line"
fn syntax_error(line: &str, err: &Error<Rule>) -> ShellError {
    // pest reports an unclosed ' and " at different places, so check quotes directly
    if let Some(quote) = unclosed_quote(line) {
        return ShellError::Parse(format!("missing closing {quote}"));
    }
    let pos = match err.location {
        InputLocation::Pos(pos) => pos,
        InputLocation::Span((start, _)) => start,
    };
    let message = match line[pos..].trim().chars().next() {
        Some(c) => format!("unexpected '{c}'"),
        None => String::from("unexpected end of line"), // E.g. `ls |`
    };
    ShellError::Parse(message)
}

// The quote that is opened but never closed, if any. Inside '...' a " is plain text and
// the other way round, so only the quote that opened counts.
//   echo 'a      -> Some('\'')
//   echo "a 'b'  -> Some('"')      (the ' pair is inside "...")
//   echo '"'     -> None
fn unclosed_quote(line: &str) -> Option<char> {
    let mut open: Option<char> = None;
    for c in line.chars() {
        match open {
            None if c == '\'' || c == '"' => open = Some(c), // Opens a quote
            Some(q) if c == q => open = None,                // Closes it
            _ => {}                                          // Any other character
        }
    }
    open
}

// list pair -> List { first, rest }: pipelines with the operators between them.
//
// Workflow:
//   1. walk the children left to right: pipeline -> push it, operator -> remember it
//   2. `&` sets background on the pipeline before it (then it acts like `;`)
//   3. pair every operator with the pipeline after it
//
//   a && b & c
//     children   pipeline a, chain_op &&, pipeline b, chain_op &, pipeline c
//     List       first = a,  rest = [(And, b [background]), (Seq, c)]
fn build_list(pair: Pair<Rule>) -> List {
    let mut pipelines: Vec<Pipeline> = Vec::new();
    let mut ops: Vec<ChainOp> = Vec::new();
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::pipeline => pipelines.push(build_pipeline(child)),
            Rule::chain_op | Rule::list_end => {
                // 2. The last pipeline pushed is the one before this `&`. last_mut() lets us
                //    change it in place. `if cond && let ..` = let chain (Rust 2024)
                if child.as_str() == "&"
                    && let Some(last) = pipelines.last_mut()
                {
                    last.background = true;
                }
                // list_end (`;`/`&` at the very end) has no pipeline after it: not stored
                if child.as_rule() == Rule::chain_op {
                    ops.push(build_chain_op(child));
                }
            }
            rule => unreachable!("list cannot contain {rule:?}"),
        }
    }
    // 3. `a && b || c`: pipelines [a, b, c], ops [And, Or]
    //    first = a, then zip pairs the rest one by one: rest = [(And, b), (Or, c)]
    //    (`first,` is short for `first: first`)
    let mut pipelines = pipelines.into_iter();
    let first = pipelines.next().expect("list starts with a pipeline");
    List {
        first,
        rest: ops.into_iter().zip(pipelines).collect(),
    }
}

// Operator text -> ChainOp:   "&&" -> And,  "||" -> Or,  ";" / "&" -> Seq
fn build_chain_op(pair: Pair<Rule>) -> ChainOp {
    match pair.as_str() {
        "&&" => ChainOp::And,
        "||" => ChainOp::Or,
        ";" | "&" => ChainOp::Seq, // After `a &` the next one runs at once
        other => unreachable!("chain_op cannot match {other:?}"),
    }
}

// pipeline pair -> Pipeline:   "ls | wc -l" -> commands [ls, wc -l], background false
fn build_pipeline(pair: Pair<Rule>) -> Pipeline {
    Pipeline {
        commands: pair.into_inner().map(build_command).collect(),
        background: false, // Set by build_list if a `&` follows
    }
}

// command pair -> Command: sorts its children into three lists.
//   X=1 grep fn main.rs > out
//     assignments [("X", 1)]   words [grep, fn, main.rs]   redirects [(Out, out)]
fn build_command(pair: Pair<Rule>) -> Command {
    let mut cmd = Command {
        assignments: Vec::new(),
        words: Vec::new(),
        redirects: Vec::new(),
    };
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::assignment => cmd.assignments.push(build_assignment(child)),
            Rule::redirect => cmd.redirects.push(build_redirect(child)),
            Rule::word => cmd.words.push(build_word(child)),
            rule => unreachable!("command cannot contain {rule:?}"),
        }
    }
    cmd
}

// assignment pair -> (name, value):   X=1 -> ("X", 1),   X= -> ("X", empty word)
fn build_assignment(pair: Pair<Rule>) -> (String, Word) {
    let mut inner = pair.into_inner();
    let name = inner.next().expect("assignment starts with a name");
    let value = match inner.next() {
        Some(word) => build_word(word),
        None => Word { parts: Vec::new() },
    };
    (name.as_str().to_string(), value)
}

// word pair -> Word: its parts in order, with the quotes stripped.
//   a"b c"'$d'$E   -> [Plain("a"), Quoted("b c"), Quoted("$d"), Var("E")]
//   "$NOPE"        -> [Quoted(""), Var("NOPE")]    (see the double_quoted branch)
//   $(pwd)         -> [CommandSub(List [pwd])]
fn build_word(pair: Pair<Rule>) -> Word {
    let mut parts = Vec::new();
    for part in pair.into_inner() {
        match part.as_rule() {
            Rule::plain => parts.push(WordPart::Plain(part.as_str().to_string())),
            Rule::variable => parts.push(build_variable(part)),
            Rule::command_sub => parts.push(build_command_sub(part)),
            Rule::single_quoted => {
                let text = part.as_str();
                // Cut off the ' at both ends (one byte each)
                parts.push(WordPart::Quoted(text[1..text.len() - 1].to_string()));
            }
            Rule::double_quoted => {
                let inner: Vec<Pair<Rule>> = part.into_inner().collect();
                // "" or "$X" (no text of its own): add an empty Quoted part, so the word
                // counts as quoted: one argument, never split, even if empty, like bash:
                //   printf [%s] "$NOPE" x -> [][x]
                let has_text = inner
                    .iter()
                    .any(|piece| piece.as_rule() == Rule::double_text);
                if !has_text {
                    parts.push(WordPart::Quoted(String::new()));
                }
                for piece in inner {
                    match piece.as_rule() {
                        Rule::variable => parts.push(build_variable(piece)),
                        Rule::command_sub => parts.push(build_command_sub(piece)),
                        _ => parts.push(WordPart::Quoted(piece.as_str().to_string())),
                    }
                }
            }
            rule => unreachable!("word cannot contain {rule:?}"),
        }
    }
    Word { parts }
}

// variable pair -> Var(name):   $HOME -> Var("HOME"),  ${HOME} -> Var("HOME"),  $? -> Var("?")
fn build_variable(pair: Pair<Rule>) -> WordPart {
    let name = pair
        .into_inner()
        .next()
        .expect("variable contains a var_name");
    WordPart::Var(name.as_str().to_string())
}

// command_sub pair -> CommandSub(list):   $(echo a; pwd) -> CommandSub(List [echo a] ; [pwd])
// The inside is a normal list, so build_list does all the work.
fn build_command_sub(pair: Pair<Rule>) -> WordPart {
    let list = pair
        .into_inner()
        .next()
        .expect("command_sub contains a list");
    WordPart::CommandSub(build_list(list))
}

// redirect pair -> Redirect:   > out.txt -> { kind: Out, target: out.txt }
fn build_redirect(pair: Pair<Rule>) -> Redirect {
    let mut inner = pair.into_inner();
    let kind = build_redirect_kind(inner.next().expect("redirect starts with an operator"));
    let target = build_word(
        inner
            .next()
            .expect("an operator is followed by a file name"),
    );
    Redirect { kind, target }
}

// Operator text -> RedirectKind:   > Out,  >> Append,  2> Err,  2>> ErrAppend,  &> Both
fn build_redirect_kind(pair: Pair<Rule>) -> RedirectKind {
    match pair.as_str() {
        ">" => RedirectKind::Out,
        ">>" => RedirectKind::Append,
        "2>" => RedirectKind::Err,
        "2>>" => RedirectKind::ErrAppend,
        "&>" => RedirectKind::Both,
        other => unreachable!("redirect_op cannot match {other:?}"),
    }
}
