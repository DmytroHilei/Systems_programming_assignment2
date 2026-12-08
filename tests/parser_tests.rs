// SPDX-License-Identifier: MIT

//! Tests for the parser's public interface: parse(line) -> AST.
//!
//!   input line --parse--> AST --assert_eq!--> the AST we expect
//!
//! Only parsing: nothing is expanded or run (tests/run.sh checks the running shell).
//! Made-up input, so the expected result is always known. Run with `cargo test`.

use rshell::ast::{ChainOp, Command, List, RedirectKind, Word, WordPart};
use rshell::error::ShellError;
use rshell::parser::parse;

// Helpers: build the expected AST pieces with less typing.
//   plain("ls") -> Word { parts: [Plain("ls")] }
fn plain(text: &str) -> Word {
    Word {
        parts: vec![WordPart::Plain(text.to_string())],
    }
}

// A line that must parse and must not be empty -> its List.
fn parse_ok(line: &str) -> List {
    parse(line).unwrap().expect("line is not empty")
}

// The only command of a line with one pipeline of one command:  "ls -l" -> Command ls -l
fn single(line: &str) -> Command {
    let list = parse_ok(line);
    assert!(list.rest.is_empty());
    assert_eq!(list.first.commands.len(), 1);
    list.first.commands[0].clone()
}

// "", "   ", "\t" -> Ok(None): no AST, not an error.
#[test]
fn empty_line() {
    assert!(parse("").unwrap().is_none());
    assert!(parse("   ").unwrap().is_none());
    assert!(parse("\t").unwrap().is_none());
}

// "ls  -la\tsrc" -> words [ls, -la, src]: split on spaces and tabs.
#[test]
fn simple_words() {
    let cmd = single("ls  -la\tsrc");
    assert_eq!(cmd.words, vec![plain("ls"), plain("-la"), plain("src")]);
}

// echo 'a b' "c $X" '$Y' ""  ->  [Quoted(a b)]  [Quoted(c ), Var(X)]  [Quoted($Y)]  [Quoted()]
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

// a"b"'c'$D${E}$?$!  ->  ONE word with 7 parts: Plain a, Quoted b, Quoted c, Var D, E, ?, !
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

// echo $ 5$  ->  words "$" and "5$": a $ with no name after it is plain text.
#[test]
fn lone_dollar() {
    assert_eq!(single("echo $ 5$").words[1..], [plain("$"), plain("5$")]);
}

// a && b || c ; d;  ->  ops [And, Or, Seq]; the last ";" is list_end, not an operator.
#[test]
fn chaining() {
    let list = parse_ok("a && b || c ; d;");
    let ops: Vec<ChainOp> = list.rest.iter().map(|(op, _)| *op).collect();
    assert_eq!(ops, vec![ChainOp::And, ChainOp::Or, ChainOp::Seq]);
    assert_eq!(list.rest[2].1.commands[0].words, vec![plain("d")]);
}

// sleep 1 & echo a && echo b &  ->  sleep and "echo b" background, ops [Seq, And].
#[test]
fn background() {
    let list = parse_ok("sleep 1 & echo a && echo b &");
    assert!(list.first.background);
    assert_eq!(list.rest[0].0, ChainOp::Seq);
    assert!(!list.rest[0].1.background); // echo a
    assert_eq!(list.rest[1].0, ChainOp::And);
    assert!(list.rest[1].1.background); // echo b &
}

// ls|grep x | wc -l  ->  one pipeline of 3 commands (spaces around | are optional).
#[test]
fn pipes() {
    let list = parse_ok("ls|grep x | wc -l");
    let names: Vec<&Word> = list.first.commands.iter().map(|c| &c.words[0]).collect();
    assert_eq!(names, vec![&plain("ls"), &plain("grep"), &plain("wc")]);
}

// > >> 2> 2>> &>  ->  Out Append Err ErrAppend Both.  "echo 2 >f": 2 is a word, > is Out.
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

// X=1 Y= cmd Z=2  ->  assignments X=1, Y=(empty); Z=2 after the command is a plain word.
// X = 1 (spaces)  ->  three words, no assignment.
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

// X=$(printf "a b" | wc -c; pwd)  ->  the value is one CommandSub holding a whole list.
// "$(pwd)"  ->  [Quoted(""), CommandSub]: the empty Quoted part marks it as quoted.
// echo a)b  ->  syntax error: `)` ends a word outside $(...).
#[test]
fn command_substitution() {
    let cmd = single(r#"X=$(printf "a b" | wc -c; pwd)"#);
    let inner = parse_ok(r#"printf "a b" | wc -c; pwd"#);
    let expected = Word {
        parts: vec![WordPart::CommandSub(inner)],
    };
    assert_eq!(cmd.assignments[0], ("X".to_string(), expected));

    let quoted = &single(r#"echo "$(pwd)""#).words[1];
    assert_eq!(quoted.parts[0], WordPart::Quoted(String::new()));
    assert!(matches!(quoted.parts[1], WordPart::CommandSub(_)));

    assert!(parse("echo a)b").is_err());
}

// echo 'a -> "missing closing '";  echo "a 'b' -> "missing closing \"";  echo '"' is fine.
#[test]
fn unclosed_quotes() {
    let message = |line| parse(line).unwrap_err().to_string();
    assert_eq!(message("echo 'a"), "syntax error: missing closing '");
    assert_eq!(message("echo \"a 'b'"), "syntax error: missing closing \"");
    assert!(parse("echo '\"'").is_ok());
}

// | ls,  ls |,  ls && && ls, ...  ->  Err(Parse) ($? = 2), never a panic.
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
