# Rust shell — ITS8020 Assignment 2 (context for Claude)

Status as of 2026-12-01: Dmytro will defend at **stage 5** in **week 15 (Tue 2026-12-08)**. Stage 6 (background processes) is out of scope. The current state of the code is not recorded here yet. Ask for the repo link or what works before suggesting changes.

## Course facts
- ITS8020 System Programming, TalTech, Autumn 2026. Second half (weeks 9–16) is Rust with **Tavo Annus**. Lectures and practices run online on Tuesdays.
- Task source: `hw.md` in https://github.com/kilpkonn/its8020-materials ("Homework: Build a Shell in Rust").
- The repo marks all six deadlines TBD. The only fixed rule is that the project "has to be defended before exam".
- Rule per Dmytro: the earlier you defend, the fewer stages are required. Week 15 means stage 5.
- Crates outside the whitelist need Tavo's approval. Crates with similar functionality are generally allowed, but ask first.

## Stages (from hw.md)
| Stage | Allowed crates | Requirements | In scope |
|---|---|---|---|
| 1 | none | REPL; builtins `cd`, `ls`, `exit` | yes |
| 2 | none | Run external commands; expand `~` → `$HOME`, `.` → current dir, `*` → matching files | yes |
| 3 | `rustyline` | History, command completion, syntax highlighting; send stdout and stderr to a file | yes |
| 4 | `rustyline` | Chaining commands; `alias` command | yes |
| 5 | `rustyline`, `pest` | Variables; proper parsing | yes |
| 6 | `rustyline`, `pest` | Background processes | **no** |

## How to read each requirement (Claude's interpretation, not from the task)
hw.md is one line per stage, so these are reasonable readings to confirm with Tavo, not facts.
- **`ls` as a builtin:** implement it in Rust with `std::fs::read_dir`, not by running `/bin/ls`. Otherwise it isn't a builtin.
- **`cd`:** `std::env::set_current_dir`. `cd` with no argument goes to `$HOME`. `cd -` is optional.
- **`exit`:** optional exit code. Ctrl-D (EOF) should also exit cleanly.
- **`.` → current dir:** unusual, because `.` already means the current directory to the OS. Probably expand a `.` path prefix to the absolute cwd. Ask if unsure.
- **`*` in stage 2, no crates:** write your own matcher (`*` and maybe `?`) over `read_dir` entries. Bash behaviour: hidden files are skipped unless the pattern starts with `.`, results are sorted, and a pattern with no match stays as literal text.
- **Stdout/stderr to a file:** `>`, `>>`, `2>`, and maybe `&>` / `2>&1`, through `Stdio::from(File)`.
- **Chaining:** at minimum `;`, `&&`, `||` with exit-status logic. Pipes (`|`) may also count. Supporting pipes is safer (`Stdio::piped()`, passing a child's stdout to the next command).
- **`alias`:** `alias name='cmd args'`, `alias` with no arguments lists them, and `unalias` is optional. Expand only the first word of a command, and guard against recursive aliases.
- **Variables:** `NAME=value` (shell variable), `export NAME[=value]` (goes to children's environment), `$NAME` / `${NAME}` expansion, `$?` = last exit status. No expansion inside single quotes, expansion inside double quotes.
- **Proper parsing:** one `pest` grammar that handles quoting, escapes, variables, redirections, chaining and globs, producing an AST. That replaces splitting on whitespace. This is the core of the stage 5 defence.

## Relevant Rust pieces
- `std::process::{Command, Stdio, ExitStatus}`: `.args()`, `.envs()`, `.current_dir()`, `.stdin/.stdout/.stderr()`, `.spawn()` + `.wait()`.
- `std::env` (`var`, `vars`, `set_current_dir`, `current_dir`, `home_dir` or `$HOME`), `std::fs::read_dir`, `std::fs::OpenOptions` (append for `>>`).
- `rustyline`: `Editor` with a `Helper` type that implements `Completer` (commands from `$PATH` and builtins, plus file names), `Highlighter` (colour builtins, strings, operators), `Hinter` and `Validator`. Save and load history in a file such as `~/.<shell>_history`.
- `pest` needs `pest_derive` for `#[derive(Parser)]` + `#[grammar = "shell.pest"]`. Check that `pest_derive` counts as part of the allowed `pest`. It almost certainly does, but it is a separate crate.

## Course material that matches the project
- **Week 2 (Tooling, running other programs):** slides on `std::process::Command` with three trick examples: `Command::new("ls -la")`, `Command::new("ls | head")`, `Command::new("ls").arg("*.rs")`. The point is that splitting arguments, pipes and globbing are the shell's job, not the OS's. Also a short history of shells (Multics, Thompson, Bourne, POSIX). Likely defence material.
- **Week 3 (Ownership and lifetimes):** useful for explaining AST ownership and borrowing in the evaluator.
- **Week 5 (Parallelism and concurrency):** one subprocess slide (`Command`, `.arg`, `.output()`). Threads and channels only matter for stage 6.
- **Week 6 (Testing, 2026-12-01):** test public interfaces. For the shell, the stable interfaces are `parse(&str) -> Ast` and the expansion functions. Property tests (for example, the parser never panics on any input) fit well.
- Week 7 (Design and architecture): system boundaries and documentation. Relevant for module structure.

## Suggested structure (only if the code doesn't have one yet)
```
src/
  main.rs       REPL loop, rustyline setup, history
  shell.pest    grammar
  parser.rs     pest -> AST (Pipeline / List with && || ; / Command with words + redirections)
  expand.rs     ~, ., *, $VAR, aliases
  exec.rs       spawn, pipes, redirections, exit status
  builtins.rs   cd, ls, exit, alias, unalias, export
  helper.rs     rustyline Completer / Highlighter / Hinter / Validator
```
Order of operations for each line: parse → alias expansion on first words → variable / `~` / `.` expansion → glob → execute. Run builtins in the shell process: `cd` and `export` in a child would have no effect.

## Defence prep
- Be able to explain the grammar rule by rule, and why it replaced string splitting.
- Why `cd`, `export` and `alias` must be builtins.
- How `&&` / `||` use exit status. How a pipe connects two children. How redirection replaces a child's stdout or stderr.
- Quoting: `echo '$HOME'` vs `echo "$HOME"`, and `echo "*"` vs `echo *`.
- Week 2's `Command` examples: why `Command::new("ls -la")` fails.
- Errors: unknown command gives a message on stderr and `$?` = 127, a parse error doesn't crash the REPL, Ctrl-C at the prompt doesn't kill the shell.
- Know one weakness of your own shell and how you would fix it.

Demo script to rehearse:
```
ls
cd ~/some/dir && pwd
echo *.rs
ls nonexistent 2> err.txt; cat err.txt
NAME=world; echo "hello $NAME" '$NAME'
export NAME; sh -c 'echo $NAME'
alias ll='ls -la'; ll
false || echo fallback
ls | grep src        (if pipes are implemented)
exit
```

## Open questions to confirm with Tavo or Moodle
- Exact week 15 defence slot, and whether stage 5 also requires everything from 1–4 to be solid. (Assumed: yes.)
- Whether "chaining" includes pipes `|`.
- What `.` → current dir means exactly.
- Whether `pest_derive` is fine (assumed: yes).
- Submission: repo link in Moodle like Assignment 1? Not confirmed.
