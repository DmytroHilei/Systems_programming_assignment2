// SPDX-License-Identifier: MIT

//! Text -> AST, using the pest grammar in shell.pest.
//! Only parses: nothing is expanded or run here. One build_* function per grammar rule.
//! The `expect`s below cannot fail: the grammar guarantees what each rule contains.

use pest::Parser;
use pest::error::{Error, InputLocation};
use pest::iterators::Pair;
use pest_derive::Parser;

use crate::ast::{ChainOp, Command, List, Pipeline, Redirect, RedirectKind, Word, WordPart};
use crate::error::ShellError;

// pest_derive generates the Rule enum (one variant per rule) and the parse function.
#[derive(Parser)]
#[grammar = "shell.pest"]
struct ShellParser;

// Public entry point. Ok(None) for an empty or blank line.
pub fn parse(line: &str) -> Result<Option<List>, ShellError> {
    let mut pairs = ShellParser::parse(Rule::line, line).map_err(|e| syntax_error(line, &e))?;
    // `line` holds an optional list and EOI: find the list, if there is one
    let list = pairs
        .next()
        .and_then(|line| line.into_inner().find(|pair| pair.as_rule() == Rule::list));
    Ok(list.map(build_list))
}

// pest's own message names grammar rules ("expected EOI"), which means nothing to a user.
// Show the character where parsing stopped instead, like bash does.
fn syntax_error(line: &str, err: &Error<Rule>) -> ShellError {
    // pest reports an unclosed quote at different places for ' and ", so check it directly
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

// list: pipelines with the operators between them.
// `&` is not an operator in the AST: it marks the pipeline before it as background, and
// the next pipeline then runs like after `;`.
fn build_list(pair: Pair<Rule>) -> List {
    let mut pipelines: Vec<Pipeline> = Vec::new();
    let mut ops: Vec<ChainOp> = Vec::new();
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::pipeline => pipelines.push(build_pipeline(child)),
            Rule::chain_op | Rule::list_end => {
                if child.as_str() == "&"
                    && let Some(last) = pipelines.last_mut()
                {
                    last.background = true;
                }
                if child.as_rule() == Rule::chain_op {
                    ops.push(build_chain_op(child));
                }
            }
            rule => unreachable!("list cannot contain {rule:?}"),
        }
    }
    // ops[i] stands between pipelines[i] and pipelines[i + 1]: pair each op with the
    // pipeline after it
    let mut pipelines = pipelines.into_iter();
    let first = pipelines.next().expect("list starts with a pipeline");
    List {
        first,
        rest: ops.into_iter().zip(pipelines).collect(),
    }
}

// "&&" -> ChainOp::And, ...
fn build_chain_op(pair: Pair<Rule>) -> ChainOp {
    match pair.as_str() {
        "&&" => ChainOp::And,
        "||" => ChainOp::Or,
        ";" | "&" => ChainOp::Seq, // After `a &` the next one runs at once
        other => unreachable!("chain_op cannot match {other:?}"),
    }
}

// pipeline: commands split by |.
fn build_pipeline(pair: Pair<Rule>) -> Pipeline {
    Pipeline {
        commands: pair.into_inner().map(build_command).collect(),
        background: false, // Set by build_list if a `&` follows
    }
}

// command: sorts its children into assignments, words and redirects.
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

// assignment: NAME and its value. `X=` has no word: the value is empty.
fn build_assignment(pair: Pair<Rule>) -> (String, Word) {
    let mut inner = pair.into_inner();
    let name = inner.next().expect("assignment starts with a name");
    let value = match inner.next() {
        Some(word) => build_word(word),
        None => Word { parts: Vec::new() },
    };
    (name.as_str().to_string(), value)
}

// word: collects its parts, strips the quotes.
fn build_word(pair: Pair<Rule>) -> Word {
    let mut parts = Vec::new();
    for part in pair.into_inner() {
        match part.as_rule() {
            Rule::plain => parts.push(WordPart::Plain(part.as_str().to_string())),
            Rule::variable => parts.push(build_variable(part)),
            Rule::single_quoted => {
                let text = part.as_str();
                // Cut off the ' at both ends (one byte each)
                parts.push(WordPart::Quoted(text[1..text.len() - 1].to_string()));
            }
            Rule::double_quoted => {
                let inner: Vec<Pair<Rule>> = part.into_inner().collect();
                if inner.is_empty() {
                    // "" is still an argument, an empty one: keep it as an empty part
                    parts.push(WordPart::Quoted(String::new()));
                }
                for piece in inner {
                    match piece.as_rule() {
                        Rule::variable => parts.push(build_variable(piece)),
                        _ => parts.push(WordPart::Quoted(piece.as_str().to_string())),
                    }
                }
            }
            rule => unreachable!("word cannot contain {rule:?}"),
        }
    }
    Word { parts }
}

// variable: $NAME, ${NAME} or $? -> just the name ("NAME", "?").
fn build_variable(pair: Pair<Rule>) -> WordPart {
    let name = pair
        .into_inner()
        .next()
        .expect("variable contains a var_name");
    WordPart::Var(name.as_str().to_string())
}

// redirect: operator + target word.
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

// ">>" -> RedirectKind::Append, ...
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
