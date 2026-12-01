// SPDX-License-Identifier: MIT

//! Tests for the public interfaces: parse and the expansion helpers.
//! Made-up input, so the expected result is always known.
//! Run with `cargo test`.

use rshell::parser::parse;

// Empty and blank lines give no AST, not an error.
#[test]
#[ignore = "parser not written yet"]
fn empty_line() {
    assert!(parse("").unwrap().is_none());
    assert!(parse("   ").unwrap().is_none());
}

// Ideas for the next tests:
//   simple words           ls -la              -> 1 command, 2 words
//   quotes                 echo 'a b' "c $X"   -> Quoted / Var parts
//   chaining               a && b || c ; d     -> ChainOp order
//   pipes                  ls | grep x         -> 2 commands in one pipeline
//   redirects              ls > f 2>> g        -> Out, ErrAppend
//   assignments            X=1 cmd             -> assignment + word
//   errors                 echo 'unclosed      -> Err(Parse)
//   glob matcher           matches("*.rs", "main.rs")
