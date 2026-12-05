// SPDX-License-Identifier: MIT

//! Tests for the parser's public interface: parse(line) -> AST.
//! Made-up input, so the expected result is always known.
//! Run with `cargo test`.

use rshell::ast::{ChainOp, Command, List, RedirectKind, Word, WordPart};
use rshell::error::ShellError;
use rshell::parser::parse;

// Helpers: build the expected AST pieces with less typing.
fn plain(text: &str) -> Word {
    Word {
        parts: vec![WordPart::Plain(text.to_string())],
    }
}

fn parse_ok(line: &str) -> List {
    parse(line).unwrap().expect("line is not empty")
}

// The only command of a line with one pipeline of one command.
fn single(line: &str) -> Command {
    let list = parse_ok(line);
    assert!(list.rest.is_empty());
    assert_eq!(list.first.commands.len(), 1);
    list.first.commands[0].clone()
}

// Empty and blank lines give no AST, not an error.
#[test]
fn empty_line() {
    assert!(parse("").unwrap().is_none());
    assert!(parse("   ").unwrap().is_none());
    assert!(parse("\t").unwrap().is_none());
}

// Words are split on spaces and tabs.
#[test]
fn simple_words() {
    let cmd = single("ls  -la\tsrc");
    assert_eq!(cmd.words, vec![plain("ls"), plain("-la"), plain("src")]);
}

// Quotes keep spaces; single quotes keep $ as text; double quotes expand it.
#[test]
fn quotes() {
    let cmd = single(r#"echo 'a b' "c $X" '$Y' """#);
    assert_eq!(
        cmd.words[1..],
        [
            Word {
                parts: vec![WordPart::Quoted("a b".into())]
            },
            Word {
                parts: vec![WordPart::Quoted("c ".into()), WordPart::Var("X".into())]
            },
            Word {
                parts: vec![WordPart::Quoted("$Y".into())]
            },
            Word {
                parts: vec![WordPart::Quoted(String::new())]
            },
        ]
    );
}

// Parts with no space between them are one word.
#[test]
fn glued_parts() {
    let cmd = single(r#"echo a"b"'c'$D${E}$?$!"#);
    assert_eq!(
        cmd.words[1].parts,
        vec![
            WordPart::Plain("a".into()),
            WordPart::Quoted("b".into()),
            WordPart::Quoted("c".into()),
            WordPart::Var("D".into()),
            WordPart::Var("E".into()),
            WordPart::Var("?".into()),
            WordPart::Var("!".into()),
        ]
    );
}

// A "$" with no name after it is plain text.
#[test]
fn lone_dollar() {
    assert_eq!(single("echo $ 5$").words[1..], [plain("$"), plain("5$")]);
}

// Operators in order, and "||" is not two pipes.
#[test]
fn chaining() {
    let list = parse_ok("a && b || c ; d;");
    let ops: Vec<ChainOp> = list.rest.iter().map(|(op, _)| *op).collect();
    assert_eq!(ops, vec![ChainOp::And, ChainOp::Or, ChainOp::Seq]);
    assert_eq!(list.rest[2].1.commands[0].words, vec![plain("d")]);
}

// `&` marks the pipeline before it as background; "&&" is still one operator.
#[test]
fn background() {
    let list = parse_ok("sleep 1 & echo a && echo b &");
    assert!(list.first.background);
    assert_eq!(list.rest[0].0, ChainOp::Seq);
    assert!(!list.rest[0].1.background); // echo a
    assert_eq!(list.rest[1].0, ChainOp::And);
    assert!(list.rest[1].1.background); // echo b &
}

// Pipes, with and without spaces around them.
#[test]
fn pipes() {
    let list = parse_ok("ls|grep x | wc -l");
    let names: Vec<&Word> = list.first.commands.iter().map(|c| &c.words[0]).collect();
    assert_eq!(names, vec![&plain("ls"), &plain("grep"), &plain("wc")]);
}

// Every redirect kind; "2>" is an operator, "2 >" is the word 2 and ">".
#[test]
fn redirects() {
    let cmd = single("cmd > a >> b 2> c 2>> d &> e");
    let kinds: Vec<RedirectKind> = cmd.redirects.iter().map(|r| r.kind).collect();
    use RedirectKind::*;
    assert_eq!(kinds, vec![Out, Append, Err, ErrAppend, Both]);
    assert_eq!(cmd.redirects[4].target, plain("e"));

    let cmd = single("echo 2 >f");
    assert_eq!(cmd.words, vec![plain("echo"), plain("2")]);
    assert_eq!(cmd.redirects[0].kind, Out);
}

// NAME=value only before the command; spaces around "=" make it plain words.
#[test]
fn assignments() {
    let cmd = single("X=1 Y= cmd Z=2");
    assert_eq!(cmd.assignments[0], ("X".to_string(), plain("1")));
    assert_eq!(
        cmd.assignments[1],
        ("Y".to_string(), Word { parts: vec![] })
    );
    assert_eq!(cmd.words, vec![plain("cmd"), plain("Z=2")]);

    assert_eq!(single("X=1").words, vec![]); // Only an assignment
    assert!(single("X = 1").assignments.is_empty());
}

// An unclosed quote names the quote; a " inside '...' does not count.
#[test]
fn unclosed_quotes() {
    let message = |line| parse(line).unwrap_err().to_string();
    assert_eq!(message("echo 'a"), "syntax error: missing closing '");
    assert_eq!(message("echo \"a 'b'"), "syntax error: missing closing \"");
    assert!(parse("echo '\"'").is_ok());
}

// Bad input is a Parse error (status 2), not a panic.
#[test]
fn syntax_errors() {
    for line in [
        "echo 'unclosed",
        "echo \"unclosed",
        "| ls",
        "ls |",
        "ls && && ls",
        "&& ls",
    ] {
        match parse(line) {
            Err(ShellError::Parse(_)) => {}
            other => panic!("{line:?} gave {other:?}"),
        }
    }
}
