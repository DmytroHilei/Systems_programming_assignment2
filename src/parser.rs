// SPDX-License-Identifier: MIT

//! Text -> AST, using the pest grammar in shell.pest.
//! Only parses: nothing is expanded or run here. One build_* function per grammar rule.

use pest::Parser;
use pest::iterators::Pair;
use pest_derive::Parser;

use crate::ast::{ChainOp, Command, List, Pipeline, Redirect, RedirectKind, Word};
use crate::error::ShellError;

// pest_derive generates the Rule enum (one variant per rule) and the parse function.
#[derive(Parser)]
#[grammar = "shell.pest"]
struct ShellParser;

// Public entry point. Ok(None) for an empty or blank line.
pub fn parse(line: &str) -> Result<Option<List>, ShellError> {
    todo!()
}

// list: pipelines with the operators between them.
fn build_list(pair: Pair<Rule>) -> List {
    todo!()
}

// "&&" -> ChainOp::And, ...
fn build_chain_op(pair: Pair<Rule>) -> ChainOp {
    todo!()
}

// pipeline: commands split by |.
fn build_pipeline(pair: Pair<Rule>) -> Pipeline {
    todo!()
}

// command: sorts its children into assignments, words and redirects.
fn build_command(pair: Pair<Rule>) -> Command {
    todo!()
}

// word: collects its parts, strips the quotes.
fn build_word(pair: Pair<Rule>) -> Word {
    todo!()
}

// redirect: operator + target word.
fn build_redirect(pair: Pair<Rule>) -> Redirect {
    todo!()
}

// ">>" -> RedirectKind::Append, ...
fn build_redirect_kind(pair: Pair<Rule>) -> RedirectKind {
    todo!()
}
