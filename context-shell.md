# Rust shell — ITS8020 Assignment 2 (context for Claude)

Updated 2026-12-02 from the current `hw.md` (unchanged since its 2026-11-22 commit; repo checked 2026-12-02, last commit 2026-11-30) the Teams transcripts of Practices 13–14 and Lecture 14, and the Notion notes for Practices 11–12. The code state below was checked 2026-12-02 against commit `2d4be27`. Re-check `git log` before relying on it.

## Code state (2026-12-02, commit `2d4be27`)
Crate `rshell` (edition 2024, Rust 1.94; `pest`/`pest_derive` 2.9, `rustyline` 18 because 19 needs a newer rustc). Modules: `ast`, `parser` + `shell.pest`, `expand`, `exec`, `builtins`, `helper`, `shell`, `error`; `lib.rs` exports them, `main.rs` holds the REPL.

**Done (deadline 1):**
- REPL on plain `stdin().read_line`, prompt flushed, Ctrl-D exits with last `$?`, `exit [N]`.
- `cd` (no argument → `$HOME`), builtin `ls` via `read_dir` with `-a`, `-l`, several paths.
- Builtins already write to `out: &mut dyn Write` / `err: &mut dyn Write` (Tavo's "builtins must be redirectable" point is covered).
- `Shell` struct: vars, exported names, aliases, `last_status`, `exit_code`; `exported_vars()` for `Command::envs` (no unsafe `set_var`).
- `ShellError` enum + `exec::report` (message on stderr, unknown command → 127).
- README with stage table, commands, error table.

**Done (deadline 2, 2026-12-03, commit 0b29ee5):**
- `exec::run_single` (builtin or program), `run_external`, `spawn` (`Command` + `.envs(exported_vars)` + assignments), `spawn_error` (NotFound → 127, PermissionDenied → 126), `status_code` (signal → 128+N).
- `expand::expand_plain` = `~` → `.` → glob if `*`/`?`; own recursive `matches`; glob only in the last path part, hidden only if the pattern starts with `.`, no match → literal, unreadable folder → error.
- SIGINT: empty handler via `libc::sigaction` with `SA_RESTART` in `main.rs` (not SIG_IGN, which children would inherit). Tested in a pty: Ctrl-C kills `sleep 5`, shell survives. `libc = "0.2"` added for this only.

**Done (parser, 2026-12-03, uncommitted at time of writing):**
- `shell.pest`: `line`/`list`/`chain_op`/`pipeline`/`command`/`assignment` (`$`)/`redirect`/`word` (`$`) with `single_quoted`, `double_quoted`, `variable` (`$NAME`, `${NAME}`, `$?`), `plain`. Own grammar, written from the lessons in Practice 14 (ordered choice, `$` on assignment), not copied from the Notion page.
- `parser.rs`: `parse` + one `build_*` per rule; `syntax_error` (char where parsing stopped) + `unclosed_quote` ("missing closing '").
- `expand_command`/`expand_word`/`expand_parts`/`lookup_var`: unquoted-only words go through `expand_plain`, other words are glued, no glob; unquoted empty `$X` → no argument, `""` → empty argument; redirect target must be one word ("ambiguous redirect").
- `exec::run_list` (`;` `&&` `||`, `$?` after every pipeline, `exit` stops the line), `run_pipeline` (single command only; pipes → "not supported yet"); `run_single` refuses redirects for now.
- `main::run_line` = `parse` → `run_list`; syntax error → status 2. `run_words` removed.
- `tests/parser_tests.rs`: 11 passing tests.

**Still `todo!()`:** `alias`/`unalias`/`export` builtins, `expand_aliases`, `run_piped`/`open_redirects`/`open_file` in `exec.rs`, `helper.rs`, and `history_path()` in `main.rs`. Bare `X=1` is parsed but not stored yet (stage 6).

**Known gaps against Tavo's points:**
- `HISTORY_FILE` is planned in `$HOME`; Tavo wants XDG (`$XDG_STATE_HOME`, default `~/.local/state`).
- No `pwd` builtin yet (deadline 4 needs it).
- `tests/parser_tests.rs` is a Rust test; deadline 5 wants a shell script running the binary via `$SHELL_BIN`.

## Suggested order for the 6 days to 2026-12-08
Everything counts now, so aim for something working at every deadline before polishing one.
1. Deadline 2: `exec::run_external` (`Command` + `.envs(shell.exported_vars())`), `~`/`.`/`*` expansion.
2. Deadline 3: rustyline editor + history (XDG path), completer/highlighter in `helper.rs`, `>`/`2>`/`>>` to `File`.
3. Deadline 4: `|`, `&&`, `||`, `;`; `alias`/`unalias`; `pwd`.
4. Deadline 6: pest grammar (start from Tavo's Practice 14 grammar), `NAME=value`, `export`, `$VAR`, `$?`, quoting. Doing the parser early saves rewriting the naive splitter from 2–4.
5. Deadline 5: `tests/run.sh` with 10 tests against `$SHELL_BIN` (Lecture 14 template).
6. Deadline 7: `cmd &`, job list, `try_wait` reaping before each prompt.

## Status and plan
- Dmytro planned to present in **week 15 (Tue 2026-12-08)** with variables + proper parsing and to skip background processes, based on the old rule "the earlier you defend, the fewer stages are required".
- **That rule is gone.** Practice 13 (2026-11-24): a student asked whether presenting in week X means later stages can be skipped. Tavo said no: everything must be done, and there are automatic tests for every stage except the testing stage. **Background processes (deadline 7) are needed for full points.**
- Presenting in week 15 still fulfils the "present once" requirement. Max 14 people per practice, few slots left, no extra slots. Check that Dmytro has a slot booked in Moodle.

## Grading and submission (hw.md + Practices 13–14)
- **Present once** in any practice (show the current state). Never presented = 0 homework points; the exam can still be taken.
- **Grade = Tavo's automatic test script** on the final submission. About 20 points ≈ 20 tests, roughly 2 per stage; each failing test costs a point. The tests are small shell programs run in your shell (cd, list something, check the output, and so on).
- Tavo uploads the script to the repo in week 15, before that practice, so you can run it yourself and know your grade. Some tests may fail on syntax details `hw.md` deliberately leaves open; fix those then.
- **Final submission:** repo URL in a Moodle field (created around week 15), **at least 3 days before your exam**. Submit only when done. Resubmitting before the exam is allowed if something went wrong; once the grade is in ÕIS after the exam, changing it is not planned.
- Exam dates are in ÕIS. The first slot is in week 16, 15 minutes after that day's practice. Pick the exam date with the 3-day submission deadline in mind.
- Crates outside the whitelist need Tavo's approval (similar crates are usually fine, ask first).

## Stages (`hw.md`, current)
| Deadline | `hw.md` week | Reviewed in practice | Allowed crates | Requirements |
|---|---|---|---|---|
| 1 | 10 | week 11 | none | REPL; builtins `cd`, `ls`, `exit` |
| 2 | 11 | week 12 | none | run external commands (basic args); expand `~` → `$HOME`, `.` → current dir, `*` → matches |
| 3 | 12 | week 13 | `rustyline` | history, command completion, syntax highlighting; stdout and stderr "piping" (redirection) to a file |
| 4 | 13 | week 14 | `rustyline` | chaining commands; `alias` and `pwd` |
| 5 | 14 | due week 15 (per Lecture/Practice 14) | `rustyline`; tests: anything, justified | 10 integration tests for `cd`, `ls`, `pwd`, `alias`, piping, expansion; must run the compiled binary, swappable |
| 6 | 15 | week 16? | `rustyline`, `pest` | variables; proper parsing |
| 7 | final submission | — | `rustyline`, `pest` | background processes |

The practice reviews run one week behind the `hw.md` week numbers (deadline 4 was "today's deadline" in the week 14 practice).

## What Tavo said about each stage (from the practices)
Things he actually said in review sessions. Treat these as the expected behaviour.

**General**
- No silent failures: an unreadable directory must print an error, not look like "no matches". Print readable errors (`ls: cannot access 'x': No such file or directory`), not `Debug` dumps.
- Every `unwrap` needs a reason; prefer `expect("why")`, `let ... else`, or handling the error and showing a new prompt. A failed command must not end the shell.
- Don't force errors into the wrong type (a `VarError` turned into an `io::Error`); use your own error type or `Box<dyn Error>`.
- Split big `main.rs` files into modules; keep state in a struct (`Shell`) passed around, not a global `static Mutex`. Don't make a directory for one file (`foo/mod.rs`).
- Too many AI-generated tests and obvious comments look bad. In review, give your own reasoning, not "Claude says".

**Deadline 1–2**
- Ctrl+D: `read_line` returns `Ok(0)`, exit cleanly. Flush the prompt after `print!`.
- `cd` with no argument → `$HOME`.
- `.`/`..`: `set_current_dir("..")` lets the OS resolve them. Tavo had expected the shell to expand them itself; either works, but know where it happens.
- `*` with no match: falling back to the literal pattern matches Bash's default (`failglob`/`nullglob` change that).
- Keep `OsStr`/`Path` for file names; `to_string_lossy` only for printing.
- An empty SIGINT handler is legitimate: the shell survives Ctrl+C, but the handler is reset on `exec`, so children still die. `libc` is OK for this even under "no crates".
- `env::set_var`/`remove_var` are `unsafe` in edition 2024 (not thread-safe). Matters for variables (deadline 6).
- History file: under XDG dirs (`$XDG_STATE_HOME`, default `~/.local/state`), not the cwd.

**Deadline 3 (Practice 13)**
- Completion: rustyline's built-in filename completer plus builtin names is the simple route.
- Redirection: pass the opened `File` to `.stdout()`/`.stderr()` so the child writes directly (fd), instead of capturing output and copying it.
- **Builtins must be redirectable too** (`ls > file` with the builtin `ls`): write builtin output to a writer parameter (`&mut dyn Write` or `W: Write + ?Sized`), not `println!`.
- Naive "token contains `>`" parsing breaks on file names with those characters; proper parsing fixes it later.
- Model redirects as `enum Redirect { Stdout(PathBuf), Stderr(PathBuf) }`; prefer `PathBuf`/`File` over `String` internally.
- ANSI codes as named constants.
- `Cargo.toml`: newest major, lowest minor that has what you use.

**Deadline 4 (Practice 14)**
- Pipes: connect `first.stdout.take()` to the next command's `.stdin()`, don't read into memory and write back.
- Alias expansion on the first word only (Bash does the same).
- `&&` and `||` are not clearly specified in `hw.md`; one reviewed shell had only `|`. Tavo's tests will define the expected behaviour, so support `|`, `&&`, `||` (and `;` is cheap).
- Sharing aliases between the rustyline helper and the executor: `Rc<RefCell<...>>` is fine single-threaded.

**Deadline 5: integration tests (Lecture 14, Practices 13–14)**
- Run the compiled binary (potentially release); the binary under test must be swappable (an env var such as `SHELL_BIN`).
- **Tavo prefers a shell script.** In Rust it's too easy to call internal functions instead of the binary. `just` is fine. Python is allowed only with a real reason ("I don't know bash" isn't one; it's an extra dependency on the grader's machine).
- Tests may use external commands (`touch`, `grep`) and chaining.
- Only test behaviour you care about; GNU coreutils' shell-script tests are the model.
- A tested POSIX sh template is on the Lecture 14 Notion page: https://app.notion.com/p/429f3b0171f68116b83cdb4c793f2ae3

**Deadline 6: variables + parsing (Practice 14 pest demo)**
- Live demo in the pest.rs online editor: `command`, short/long flags, arguments, expressions joined by `|`/`&&`/`||`, a separate `alias` rule (because of `=`), assignment `name=value`, and `$( ... )` command substitution (not required).
- Lessons: most bugs were whitespace rules eating spaces; PEG choice is ordered (put `"||"` before `"|"`); an assignment only reveals itself at `=` (why languages use `let`); a grammar is one source of truth.
- A tested, cleaned-up grammar is on the Practice 14 page: https://app.notion.com/p/42af3b0171f681e89b93cf14b3d388c3
- Use `$` (compound-atomic) on the assignment rule so `x =1` isn't an assignment; re-enable whitespace inside `$( )` with `!`.

**Deadline 7: background processes (not discussed in class yet; Claude's reading)**
- `cmd &`: `spawn()` without waiting, print a job number and PID, keep the `Child` in a job list.
- Reap finished jobs before each prompt with `child.try_wait()` and report "[1] Done cmd"; otherwise they become zombies.
- Optional: `jobs` builtin, `wait`. `fg`/`bg` and process groups are a lot more work (`CommandExt::process_group`), probably not tested.
- Grammar: `&` after a pipeline, distinct from `&&` (ordered choice again).

## Other reasonable readings (Claude's, not confirmed)
- `ls` as a builtin means `std::fs::read_dir`, not running `/bin/ls`.
- `exit` takes an optional exit code.
- Variables: `NAME=value`, `export NAME[=value]` for children, `$NAME`/`${NAME}`, `$?` = last exit status; no expansion inside single quotes, expansion inside double quotes. Store shell variables in the `Shell` struct and pass exported ones with `Command::env`, which avoids the unsafe `set_var`.
- Order per line: parse → alias expansion (first word) → variable / `~` / `.` expansion → glob → execute. Builtins (`cd`, `alias`, `export`) must run in the shell process.
- Unknown command: message on stderr, `$?` = 127.

## Suggested structure (only if the code doesn't have one yet)
```
src/
  main.rs       thin: rustyline setup, history, REPL loop
  lib.rs        Shell struct (cwd, aliases, variables, jobs) and run_line()
  shell.pest    grammar
  parser.rs     pest -> AST (pipeline / list with && || ; & / command with words + redirections)
  expand.rs     ~, ., *, $VAR, aliases
  exec.rs       spawn, pipes, redirections, exit status, background jobs
  builtins.rs   cd, ls, pwd, exit, alias, export (all take a writer)
  helper.rs     rustyline Completer / Highlighter / Hinter / Validator
tests/
  run.sh        integration tests against $SHELL_BIN
```

## Course material that matches the project (course week numbering, Notion pages)
- Lecture 10: `std::process::Command` and why `Command::new("ls -la")`, `"ls | head"`, `.arg("*.rs")` don't work (splitting, pipes, globbing are the shell's job).
- Lecture 11: ownership and lifetimes (rustyline's `highlight<'l>` signature, borrowing tokens from the input buffer).
- Lecture 12: FFI; a student's shell calls C `glob` through FFI.
- Lecture 13: `Command` pipelines and redirection, `Rc`/`Arc`, `Mutex`, `LazyLock`.
- Lecture 14: testing, the homework test section and the sh template.
- Practices 11–14: the review points above.

## Defence and exam prep
- Explain the grammar rule by rule and why it replaced string splitting.
- Why `cd`, `export`, `alias` must be builtins; how `&&`/`||` use exit status; how a pipe connects two children; what `.stdout(file)` does with file descriptors (Tavo used exactly this as an example of an exam-style question).
- Why the tests are a shell script that only runs the binary.
- Quoting: `echo '$HOME'` vs `echo "$HOME"`, `echo "*"` vs `echo *`.
- Know one weakness of your shell and how you'd fix it.

Demo script:
```
ls
cd ~/some/dir && pwd
echo *.rs
ls nonexistent 2> err.txt; cat err.txt
ls > out.txt; cat out.txt          (builtin ls redirected)
alias ll=ls; ll
false || echo fallback
ls | grep src
NAME=world; echo "hello $NAME" '$NAME'
sleep 2 &
exit
```

## Still open
- Exact behaviour Tavo's tests expect for `&&`/`||`, quoting and variables: wait for the test script (week 15) and run it.
- Whether deadline 6 is reviewed in week 16 (likely; the practices run a week behind `hw.md`).
- `pest_derive` alongside `pest`: assumed fine; the demo followed the pest book, which uses it.
