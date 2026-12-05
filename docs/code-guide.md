# How rshell works

This guide explains the code stage by stage: what each part does, how it does it, and why it is
written that way. The README says *what* the shell can do; this file says *how*. Each section
names the functions it talks about, so you can open the file next to it and follow along.

Read it in order. Later stages build on the earlier ones, and each Rust idea is explained the
first time it appears. The order is not quite the stage numbers: parsing (part of stage 6) comes
right after stage 2, because stages 3 to 7 all work on the tree the parser builds, and the tests
(stage 5) come last, because they test everything else. At the end there is a list of Rust ideas with the place each one is used,
and a list of likely exam questions with short answers.

## Contents

1. [The path of one line](#1-the-path-of-one-line)
2. [Stage 1: the loop, the state, the errors, the first builtins](#2-stage-1-the-loop-the-state-the-errors-the-first-builtins)
3. [Stage 2: running programs and expanding words](#3-stage-2-running-programs-and-expanding-words)
4. [Ctrl-C and signals](#4-ctrl-c-and-signals)
5. [Parsing with pest (stage 6, explained early)](#5-parsing-with-pest-stage-6-explained-early)
6. [Stage 3: rustyline and redirects](#6-stage-3-rustyline-and-redirects)
7. [Stage 4: chaining, pipes, aliases, pwd](#7-stage-4-chaining-pipes-aliases-pwd)
8. [Stage 6: variables](#8-stage-6-variables)
9. [Stage 7: background jobs](#9-stage-7-background-jobs)
10. [Stage 5: the test script](#10-stage-5-the-test-script)
11. [Rust ideas and where they are used](#11-rust-ideas-and-where-they-are-used)
12. [Likely questions](#12-likely-questions)

---

## 1. The path of one line

Take the line `ls *.rs | wc -l && echo ok`. This is what happens to it:

| Step | Where | What comes out |
|---|---|---|
| 1. Read | `main.rs`: `repl` | The text `ls *.rs \| wc -l && echo ok` |
| 2. Parse | `parser.rs` with `shell.pest` | A tree: a `List` with two `Pipeline`s joined by `&&`. The first has two `Command`s |
| 3. Run the list | `exec.rs`: `run_list` | Runs the first pipeline, looks at `$?`, decides whether to run the second |
| 4. Expand | `expand.rs`: `expand_command` | For each command: `["ls", "a.rs", "b.rs"]` and `["wc", "-l"]` |
| 5. Run the pipeline | `exec.rs`: `run_piped` | `ls` (a builtin) and `wc` (a program), connected by a pipe |
| 6. Store `$?` | `exec.rs`: `run_list` | `shell.last_status` = status of `wc`, then of `echo` |

The steps are kept apart on purpose. The parser does not know about files or variables, expansion
does not run anything, and the code that runs commands never looks at the text. Each piece can be
understood, and tested, on its own.

`lib.rs` holds all the modules, and `main.rs` only has the loop. The tests in `tests/` can use the
modules through the library, which a binary-only crate would not allow.

---

## 2. Stage 1: the loop, the state, the errors, the first builtins

### The state: `Shell` (`shell.rs`)

Everything the shell must remember between lines lives in one struct:

```rust
pub struct Shell {
    vars: HashMap<String, String>,    // NAME=value
    exported: HashSet<String>,        // names passed to programs
    aliases: HashMap<String, String>,
    pub last_status: i32,             // $?
    pub exit_code: Option<i32>,       // Some(code) once `exit` ran
    pub jobs: Vec<Job>,               // background jobs
    pub interactive: bool,            // a person at a terminal?
}
```

The struct is created once in `main` and passed down as `&mut Shell` to every function that
needs to change it. The teacher pointed out in a practice session that a global `static` with a `Mutex`
works too, but it is more complicated: passing the struct makes it visible which functions can
change the state.

**`Option<i32>` for `exit_code`.** `None` means "keep running", `Some(3)` means "`exit 3` was
called". The loop is `while shell.exit_code.is_none()`. An `i32` with a special value like `-1`
would also work, but `Option` makes "no value" a separate case that the compiler forces you to
handle.

**Fields without `pub`** (`vars`, `aliases`) can only be changed through methods like `set_var`.
That keeps rules in one place: `set_var` also marks variables that came from the environment as
exported (see stage 6).

### The errors: `ShellError` (`error.rs`)

Every function that can fail returns `Result<T, ShellError>`. `ShellError` is an enum with one
variant per kind of failure:

| Variant | Example | `$?` |
|---|---|---|
| `Parse(msg)` | `echo 'abc` | 2 |
| `Usage(msg)` | `cd a b` | 2 |
| `CommandNotFound(name)` | `foo` | 127 |
| `NotExecutable(name)` | `./noexec.sh` | 126 |
| `Failure(msg)` | `alias nope` | 1 |
| `Io(context, io::Error)` | `cd nope` | 1 |

Two methods turn an error into what the user sees:

- `status()` gives the exit code. Its `match` has no `_ =>` arm, so adding a new variant without
  deciding its code is a compile error.
- `impl fmt::Display` gives the message. Implementing `Display` is what makes `format!("{err}")`
  and `err.to_string()` work.

Every error from running a line goes through `exec::report` (only `main.rs` prints a few startup
and history errors itself). `report` adds the `rshell: ` prefix and returns the status, so the
caller can write `shell.last_status = report(&e, &mut io::stderr())`.

`Io` keeps the original `io::Error` instead of turning it into a string. The context string says
what the shell was doing (`"cd: nope"`), and the `io::Error` says what went wrong
(`No such file or directory`). There is no `From<io::Error>` for `ShellError` on purpose: then `?`
cannot silently turn an `io::Error` into a `ShellError`, and every call has to say what it was doing
with `map_err`.

### The builtins (`builtins.rs`)

`run_builtin` splits `argv` into the name and the arguments with `split_first`, and calls the right
function with a `match` on the name. Each builtin returns `Result<i32, ShellError>`, and
`run_builtin` turns an error into a message with `report`.

**Slice patterns.** `cd` and `exit` match on the argument slice:

```rust
let dir = match args {
    [] => /* no argument: $HOME */,
    [dir] => dir.clone(),
    _ => return Err(ShellError::Usage(String::from("cd: too many arguments"))),
};
```

`[]` matches an empty slice, `[dir]` exactly one element (and names it), `_` anything else. This
replaces `if args.len() == 0 ... else if args.len() == 1 ...` and indexing with `args[0]`, which
could panic.

**Why the builtins take `out: &mut dyn Write`.** `ls` does not call `println!`. It writes to
whatever `out` it is given. `dyn Write` means "any type that implements the `Write` trait": the
terminal (`io::Stdout`), an open `File`, or a `Vec<u8>` in memory. The same `ls` code then works
for `ls`, `ls > file` and `ls | grep x` without knowing which one it is. The teacher made this
point in a review: builtins must be redirectable too.

**`ls`** reads options first (`-a`, `-l`, combined like `-la`), then lists each path:

- `list_dir` reads a folder with `fs::read_dir`, skips hidden names without `-a`, and sorts the
  names, because `read_dir` gives them in no particular order.
- `let Ok(meta) = entry.metadata() else { continue };` is a `let ... else`: if the pattern does not
  match, the `else` block must leave (here: skip this file). A file can be deleted between
  `read_dir` and `metadata`, and that should not stop the listing.
- `print_entries` prints in one of three layouts (the `Layout` enum): one row for the terminal,
  one name per line for a pipe or file, or the long `-l` format. The real `ls` also switches to one
  name per line when its output is not a terminal, which is why `ls | wc -l` counts files.

### The loop (`main.rs`)

`main` returns `ExitCode`, Rust's type for a process exit status. At the end:

```rust
let code = shell.exit_code.unwrap_or(shell.last_status);
ExitCode::from(code as u8)
```

`exit 5` gives 5; Ctrl-D gives the last `$?`, like bash. `as u8` keeps the lowest 8 bits, which is
what the OS does anyway: `exit 256` ends as 0.

**Three ways to start it.** `main` matches on the command-line arguments with a slice pattern:

| Arguments | Mode | Function |
|---|---|---|
| none | interactive (or reading a pipe) | `repl` |
| `-c TEXT` | run the text, then exit | `run_text` |
| `SCRIPT` | run the file, then exit | `run_script`, which reads the file and calls `run_text` |

`run_text` runs the text line by line with the same `run_line` as the interactive loop, so a
newline separates commands like `;` does. A script that cannot be opened gives status 127, like
bash. `-c` and scripts are not required by the task, but they make the shell easy to test and to
use from other programs.

---

## 3. Stage 2: running programs and expanding words

### Starting a program (`exec.rs`: `spawn`, `run_single`)

Rust's `std::process::Command` (renamed `Process` in this file, because `Command` is also the name
of an AST type) does the fork and exec:

```rust
let mut process = Process::new(name);
process
    .args(args)                    // each argument as it is
    .envs(shell.exported_vars())   // exported shell variables
    .envs(cmd.assignments.clone()) // X=1 cmd: only for this command
    .stdin(stdin)
    .stdout(stdout)
    .stderr(stderr);
process.spawn()
```

- `Process::new("ls")` with no `/` searches `$PATH` by itself.
- `.args` passes every argument separately. There is no splitting and no globbing by the OS:
  `Command::new("ls -la")` would look for a program literally named `ls -la`, and `.arg("*.rs")`
  passes the two characters `*.rs`. Splitting and globbing are the shell's job, which is what
  `expand.rs` does before this.
- `Stdio::inherit()` means "use the same stdin/stdout/stderr as the shell", so the program talks to
  the terminal directly.
- `spawn()` starts the program and returns a `Child` without waiting. `child.wait()` then blocks
  until it ends and returns an `ExitStatus`.

**Turning the exit status into `$?`** (`status_code`): `status.code()` is `Some(n)` for a normal
exit. It is `None` if a signal killed the program; then the shell uses `128 + signal number`, like
bash. `status.signal()` comes from the `ExitStatusExt` trait, which exists only on Unix, so it has
to be imported (`use std::os::unix::process::ExitStatusExt`).

**Why a program did not start** (`spawn_error`): `spawn` returns an `io::Error`. Its `kind()` tells
what happened: `NotFound` becomes "command not found" (127), `PermissionDenied` becomes "permission
denied" (126).

The name in the error is the expanded `argv[0]`. That is why `./noexec.sh` is reported as
`/full/path/noexec.sh: permission denied`: the `.` at the start was already expanded to the current
folder (see below).

### Expanding words (`expand.rs`)

Expansion turns AST words into the final strings. For a word made only of unquoted text,
`expand_plain` does three steps in order:

1. `expand_tilde`: `~` or `~/x` at the start becomes `$HOME` or `$HOME/x`.
2. `expand_dot`: `.` or `./x` at the start becomes the current folder.
3. `glob`, if the word contains `*` or `?`.

Both `expand_tilde` and `expand_dot` use the same pattern:

```rust
let rest = match text.strip_prefix('~') {
    Some(rest) if rest.is_empty() || rest.starts_with('/') => rest,
    _ => return text.to_string(),
};
```

`strip_prefix` returns `Some(rest)` if the text starts with `~`. The match guard (`if ...`) accepts
only `~` alone or `~/...`, so `~user` and `.hidden` are left alone.

**`glob`** splits the pattern at the last `/` into a folder and a file pattern (`src/` and `*.rs`),
lists the folder, and keeps the names that match. Details that matter:

- No match gives the pattern back unchanged, like bash: `echo *.zzz` prints `*.zzz`.
- A folder that does not exist counts as no match, but any other error (like "permission
  denied") is reported. The teacher's rule: no silent failures.
- Hidden files only match if the pattern starts with `.`.
- The results are sorted.

**The matcher** (`match_from`) is recursive and works on `&[char]` slices:

```rust
match pattern.split_first() {
    None => name.is_empty(),
    Some(('*', rest)) => (0..=name.len()).any(|skip| match_from(rest, &name[skip..])),
    Some(('?', rest)) => !name.is_empty() && match_from(rest, &name[1..]),
    Some((c, rest)) => name.first() == Some(c) && match_from(rest, &name[1..]),
}
```

Read it as: an empty pattern matches only an empty name. `*` tries to swallow 0, 1, 2, ...
characters, and succeeds if the rest of the pattern matches what is left for any of them. `?`
swallows exactly one character. Any other character must be equal. It works on `char`s, not bytes,
so `?` matches one letter even if it is `ä` (two bytes in UTF-8).

---

## 4. Ctrl-C and signals

When you press Ctrl-C, the terminal sends the signal SIGINT to every process in its *foreground
process group*: the shell and the program it is waiting for. By default SIGINT kills a process. So
without any handling, Ctrl-C would kill the shell too.

`install_sigint_handler` in `main.rs` installs an empty handler with `libc::sigaction`:

```rust
extern "C" fn on_sigint(_sig: libc::c_int) {}
```

**Why a handler and not `SIG_IGN` (ignore).** An ignored signal stays ignored after `exec`, so every
program started by the shell would ignore Ctrl-C, and `sleep 100` could not be stopped. A handler
is reset to the default by `exec`, because the handler's code does not exist in the new program.
So the shell survives, and its children still die. The teacher confirmed this is the intended
solution, and that `libc` is fine for it.

**The rest of the function:**

- `unsafe { ... }`: `sigaction` is a C function. Rust cannot check what it does with the pointers,
  so the call has to be in an `unsafe` block. The `// SAFETY:` comment says why it is sound: the
  struct is zeroed and filled in, and an empty handler cannot break anything when it interrupts the
  program at a random point.
- `std::mem::zeroed()` gives an all-zero struct, like `= {0}` in C.
- `on_sigint as extern "C" fn(libc::c_int) as libc::sighandler_t`: the C struct stores the handler
  as an integer, so the function becomes a function pointer, and the pointer becomes that integer.
- `SA_RESTART`: if Ctrl-C arrives while the shell is blocked in `read` or `wait`, the call
  continues instead of failing with "interrupted" (EINTR).
- `io::Error::last_os_error()` reads `errno` after a failed C call.

At the prompt, rustyline puts the terminal in "raw mode", where Ctrl-C is just a key. rustyline
then returns `ReadlineError::Interrupted`, and the loop shows a new prompt.

**SIGPIPE.** Rust programs ignore SIGPIPE, so a write to a closed pipe returns an error instead of
killing the program. That is good for the shell. Rust's `Command` resets SIGPIPE to the default in
every child, so `yes | head -1` still works: `yes` is killed when `head` exits.

---

## 5. Parsing with pest (stage 6, explained early)

### Why a grammar

Before the parser, a line was cut at spaces with `split_whitespace`. That cannot handle
`echo "a b"` (one argument with a space), `ls|wc` (no spaces around `|`) or `2> err` (an operator
that starts with a digit). A grammar describes the whole syntax in one place. The teacher's point
from the practice: with a grammar you *know* what is valid, instead of guessing in several
functions that might disagree.

### The grammar (`shell.pest`)

```
line       = { SOI ~ list? ~ EOI }
list       = { pipeline ~ (chain_op ~ pipeline)* ~ list_end? }
chain_op   = { "&&" | "||" | ";" | "&" }
pipeline   = { command ~ ("|" ~ !"|" ~ command)* }
command    = { assignment* ~ (redirect | word)+ | assignment+ }
assignment = ${ name ~ "=" ~ word? }
redirect   = { redirect_op ~ word }
word       = ${ (single_quoted | double_quoted | variable | plain)+ }
```

How to read it: `~` means "followed by", `|` means "or", `*` zero or more, `+` one or more, `?`
optional. `SOI` and `EOI` are the start and end of the input, so the whole line must match.

**The four kinds of rules:**

| Kind | Spaces skipped inside? | Inner rules visible? | Used for |
|---|---|---|---|
| `{ }` normal | yes | yes | `list`, `pipeline`, `command`: `a && b` and `a&&b` both work |
| `${ }` compound-atomic | no | yes | `word`, `assignment`: no spaces inside, but the parts are kept |
| `@{ }` atomic | no | no | `plain`, `name`: one piece of text |
| `_{ }` silent | | does not appear at all | `special`, `WHITESPACE` |

`WHITESPACE` is a special name: pest inserts it automatically between the parts of every normal
rule. That is why `assignment` is `$`: inside it no spaces are allowed, so `X = 1` is not an
assignment but three words, like in bash.

**PEG: ordered choice.** `a | b` tries `a` first, and if it fits, `b` is never tried. pest does not
come back to try another choice later. Three places depend on this:

- `chain_op`: `"&&"` before `"&"`. Otherwise in `a && b` the first `&` would be taken as
  "background", and the second `&` would then be a syntax error.
- `redirect_op`: `"2>>"` before `"2>"`, `">>"` before `">"`.
- `command`: `redirect` before `word`. Otherwise `2> err` would be the argument `2`.

`"|" ~ !"|"` uses `!`, which means "not followed by" without using up any text. A single `|` is a
pipe; `||` is not two pipes.

**Words** are glued from parts: `a"b c"'d'$X` is one argument with four parts. `plain` is
"anything up to a space, quote, operator or `$NAME`":

```
plain = @{ (!(special | variable) ~ ANY)+ }
```

A `$` with no name after it is not a `variable`, so it stays in `plain`: `echo 5$` prints `5$`.

### From pest's output to the tree (`parser.rs`)

`#[derive(Parser)] #[grammar = "shell.pest"]` makes `pest_derive` generate, at compile time, a
`Rule` enum (one variant per rule) and a `parse` function. A grammar mistake is a compile error.

`ShellParser::parse(Rule::line, text)` returns `Pair`s. A `Pair` is one matched rule: you can ask
its rule (`as_rule()`), its text (`as_str()`) and its children (`into_inner()`).

There is one `build_*` function per rule, and each turns a `Pair` into an `ast.rs` type:

- `build_command` loops over the children and sorts them by rule into assignments, words and
  redirects.
- `build_word` turns each part into a `WordPart`: `Plain`, `Quoted` (the quotes are cut off) or
  `Var`. `""` becomes `Quoted("")`, so `echo ""` still passes one empty argument.
- `build_list` pairs each operator with the pipeline after it. A `&` sets `background = true` on
  the pipeline before it and then acts like `;`.

**`expect` and `unreachable!` in the build functions.** These can only fail if the grammar and the
Rust code disagree. For example, a `list` always starts with a `pipeline`. Bad user input never
gets there, because pest rejects it before any `build_*` function runs. That is why the build
functions return plain values instead of `Result`, and why each `expect` message says what the
grammar guarantees.

**Syntax errors.** pest's own messages name grammar rules ("expected EOI"), which mean nothing to a
user. `syntax_error` shows the character where parsing stopped instead (`unexpected ';'`), and
`unclosed_quote` checks separately for a quote that was never closed, which gives
`missing closing '`.

---

## 6. Stage 3: rustyline and redirects

### The line editor (`main.rs`: `repl`)

```rust
// Simplified: the real code uses a match instead of ?, because repl returns nothing
let config = Config::builder().completion_type(CompletionType::List).build();
let mut editor: Editor<ShellHelper, DefaultHistory> = Editor::with_config(config)?;
editor.set_helper(Some(ShellHelper::new()));
```

`Editor<H, I>` is generic: `H` is the helper type (ours is `ShellHelper`), `I` the history type.
`readline(prompt)` returns:

| Result | Meaning | What the loop does |
|---|---|---|
| `Ok(line)` | A line was entered | Adds it to the history, runs it |
| `Err(Interrupted)` | Ctrl-C at the prompt | Nothing: a new prompt |
| `Err(Eof)` | Ctrl-D, or the end of piped input | Leaves the loop |
| other `Err` | Reading failed | Prints the error, leaves the loop |

When stdin is not a terminal (a pipe, as in the tests), rustyline prints no prompt and simply reads
lines. So the same loop works for a person and for a test script, and the test output contains
only what the commands print.

**History** is loaded at the start and saved at the end, but only if stdin is a terminal
(`io::stdin().is_terminal()`, from the `IsTerminal` trait). Otherwise running the tests would fill
your history with test lines. The file is in the XDG state folder (`history_path`):
`$XDG_STATE_HOME/rshell/history`, or `~/.local/state/rshell/history`. The teacher asked for XDG
instead of a file in the current folder. `history_path` works with `OsString` and `PathBuf`, not
`String`, because a folder name does not have to be valid UTF-8.

### The helper (`helper.rs`)

rustyline asks the helper for help while the user types. The helper is a struct that implements
four traits; each trait is one feature:

| Trait | Method | What ours does |
|---|---|---|
| `Completer` | `complete` | Command names for a command position (first word, or after `\|` `;` `&&` `\|\|` `&`), file names for the rest |
| `Highlighter` | `highlight` | Colours the line |
| `Hinter` | `hint` | Grey rest of a matching history line |
| `Validator` | (default) | Accepts every line |

`impl Helper for ShellHelper {}` is empty: `Helper` only says "this type implements all four".

**Completion.** `word_start` finds where the word under the cursor begins. `is_command_position`
checks what comes before it: nothing, or `|`, `&` or `;`, means it is a command name. Command names
come from `self.commands` (builtins plus every executable file in `$PATH`, collected once in
`ShellHelper::new`) and the current alias names. Other words go to rustyline's own
`FilenameCompleter`.

**Highlighting.** `highlight` walks through the line once and adds colour codes around pieces.
ANSI colour codes are invisible text the terminal understands, like `"\x1b[32m"` for green. They
are named constants (`GREEN`, `RED`, ...), as the teacher asked. The first word of each command is
green if `is_known_command` finds it, red otherwise.

The highlighter does not use the pest parser. While typing, the line is usually unfinished
(`echo "abc`), and the grammar would reject it. A small scanner that never fails is the better
tool here.

It returns `Cow<str>` ("clone on write"): either a borrowed `&str` (no change) or an owned
`String` (changed). Ours always returns `Cow::Owned`, because it always adds colour codes.

**Aliases in the helper.** The helper is owned by the editor, and the aliases by the `Shell`. Before
each prompt, `repl` copies the current names into the helper with
`editor.helper_mut()` and `set_aliases`. The teacher mentioned `Rc<RefCell<...>>` for sharing data
between the two; copying a few names before each prompt is simpler and needs no shared ownership.

### Redirects (`exec.rs`: `open_redirects`, `open_file`)

`open_redirects` opens every redirect file in order and keeps at most one file for stdout and one
for stderr (the last one wins, like bash):

```rust
OpenOptions::new().write(true).create(true).append(append).truncate(!append).open(path)
```

`>` empties the file (`truncate`), `>>` adds to the end (`append`).

**For a program**, the open `File` is turned into a `Stdio` and given to the child:

```rust
let stdout = redirs.stdout.map_or(Stdio::inherit(), Stdio::from);
```

`map_or(default, f)`: if there is a file, `Stdio::from(file)`; if not, inherit the terminal. At the
OS level the child's file descriptor 1 *is* the file, so the program writes into it directly; the
shell does not copy anything. The teacher used exactly this as an example: "what does
`.stdout(file)` do with file descriptors?"

**For `&>`**, the file is opened once and `try_clone` makes a second handle to the same open file
(this is `dup` underneath). Both handles share one write position, so stdout and stderr lines
follow each other instead of overwriting each other.

**For a builtin** (`run_builtin_to`), the file is passed as the `out` or `err` writer:

```rust
let mut err: Box<dyn Write> = match redirs.stderr {
    Some(file) => Box::new(file),
    None => Box::new(io::stderr()),
};
```

`File` and `Stderr` are different types, and a variable can only have one type. `Box<dyn Write>`
solves this: a pointer to "some type that implements `Write`". Both arms produce the same type,
`Box<dyn Write>`.

For stdout, `run_builtin_to` has three cases, written as one `match` on a pair:

| `redirs.stdout` | `buffer` | Output goes to | Is it a terminal? |
|---|---|---|---|
| `Some(file)` | anything | the redirect file | no |
| `None` | `Some(buffer)` | a `Vec<u8>` (builtin inside a pipe) | no |
| `None` | `None` | `io::stdout()` | asked with `is_terminal()` |

The "is it a terminal" answer is passed to `run_builtin` for `ls`, which prints one row for a
terminal and one name per line otherwise. In the last case, `is_terminal()` is asked *before* the
call, because the call borrows `stdout` mutably, and Rust does not allow reading it at the same
time. `flush()` afterwards makes sure everything the builtin wrote is on the screen before the next
program writes to the same terminal.

**Order in `run_single`.** The redirects are opened first, before checking whether there is a
command at all. So `> file` alone creates (or empties) the file, like in bash. Then: no words means
only assignments (`X=1`), a builtin runs with `run_builtin_to`, and anything else is spawned with
the files as its stdout and stderr.

---

## 7. Stage 4: chaining, pipes, aliases, pwd

### Chaining (`exec.rs`: `run_list`)

```rust
shell.last_status = run_pipeline(&list.first, shell);
for (op, pipeline) in &list.rest {
    if shell.exit_code.is_some() { break; }
    let run = match op {
        ChainOp::Seq => true,
        ChainOp::And => shell.last_status == 0,
        ChainOp::Or => shell.last_status != 0,
    };
    if run { shell.last_status = run_pipeline(pipeline, shell); }
}
```

- `$?` is stored after every pipeline, so `false; echo $?` prints 1.
- A skipped pipeline keeps the old `$?`. In `false && x || echo y`, `x` is skipped, `$?` is still 1,
  so `||` runs `echo y`. Bash behaves the same.
- `exit` stops the rest of the line.
- Each pipeline is expanded just before it runs, not when the line is parsed. In `cd src; ls *.rs`,
  the `*` has to see the files in `src`.

`run_pipeline` expands all commands of one pipeline first:

```rust
let cmds: Result<Vec<Expanded>, ShellError> =
    pipeline.commands.iter().map(|cmd| expand_command(cmd, shell)).collect();
```

`map` gives one `Result<Expanded, ShellError>` per command. `collect()` can gather an iterator of
`Result`s into one `Result<Vec<_>, _>`: `Ok` with all the values if every item was `Ok`, or the
first `Err`, at which point it stops. It does the same job as a `for` loop with `?` inside. Then
one `match` picks the way to run it: background, a single command, or a pipe.

### Pipes (`exec.rs`: `run_piped`, `start_piped`)

A pipe is a pair of file descriptors made by the OS: what is written into one end can be read from
the other. In `ls | wc`, `ls`'s stdout is the write end and `wc`'s stdin is the read end. Both
programs run at the same time.

`start_piped` goes through the commands in order and keeps `next_stdin`, the read end left by the
previous command:

```rust
let default_out = if is_last { Stdio::inherit() } else { Stdio::piped() };
let stdout = redirs.stdout.map_or(default_out, Stdio::from);
...
match spawn(cmd, stdin, stdout, stderr, background, shell) {
    Ok(mut child) => {
        next_stdin = child.stdout.take().map(Stdio::from);
        children.push((name.clone(), child));
    }
    Err(e) => last_status = Some(report(&e, &mut io::stderr())),
}
```

- `Stdio::piped()` asks Rust to create a pipe for the child's stdout. The child gets the write end;
  the shell gets the read end as `child.stdout` (an `Option<ChildStdout>`).
- `take()` moves the read end out of the `Child`, leaving `None` behind. The next command now owns
  it, and `Stdio::from` turns it into its stdin.
- This is what the teacher asked for: the processes are connected directly through the OS, and the
  data never passes through the shell.

**The shell must not keep pipe ends open.** A reader sees end of file only when *every* write end
is closed. `spawn` closes the shell's copy of the child's write end right after starting the
child, so when `ls` exits, `wc` sees the end and finishes. The read end handed to `wc` is closed in
the shell too, when the `Command` that took it is dropped at the end of `spawn`. If the shell kept
a write end, `wc` would wait forever; if it kept a read end, a writer like `yes` would never be told
that `head` has stopped reading.

**A builtin in a pipe** (`ls | grep rs`) is not a process, so it has no stdout to connect. Instead
it writes into a `Vec<u8>` (which implements `Write`), and `feed_pipe` puts that into a real pipe:

```rust
let (reader, mut writer) = io::pipe()?;
thread::spawn(move || {
    let _ = writer.write_all(&data);
});
Ok(Stdio::from(reader))
```

The thread is needed because a pipe holds only about 64 KiB. Writing more before anyone reads would
block the shell forever, and the reader (`grep`) is started only after this function returns. With
a thread, the writing waits in the background while the shell starts `grep`. `move` gives the
thread ownership of `data` and `writer`. When the thread finishes, `writer` is dropped, the write
end closes, and `grep` sees the end of file.

**Which status, and when it is known.** `start_piped` returns a `Started` struct: the running
children, and `last_status: Option<i32>`. The status of the last command is sometimes known before
any waiting: when the last command is a builtin (it already ran) or a program that could not
start (the error already gave 127). Then it is `Some(status)`. If the last command is a running
program, it is `None`, and the status comes from waiting. `last_status` is reset to `None` at the
start of every round of the loop, so only the last command's value is left at the end.

`run_piped` then waits for every child, in order, and returns
`started.last_status.unwrap_or(last_code)`: the known status, or else the status of the last child
waited for. A child that is never waited for stays a zombie (see stage 7). Like bash, the status of
the pipeline is the status of the last command: `false | true` gives 0.

**A builtin in a pipe cannot change the shell.** In bash, every part of a pipeline runs in its own
child process, a *subshell*. So `cd /tmp | cat` changes the folder only in that child, which ends
right away, and `exit 3 | cat` does not end the shell. rshell does not fork for builtins, so
`run_builtin_isolated` gets the same result another way:

```rust
let mut copy = shell.subshell();
let cwd = env::current_dir().ok();
let status = run_builtin_to(argv, &mut copy, redirs, buffer);
if let Some(dir) = cwd {
    let _ = env::set_current_dir(dir);
}
```

- `shell.subshell()` makes a copy of the state: variables, aliases, `$?`. The builtin changes the
  copy, and the copy is dropped at the end of the function. `exit` sets only the copy's
  `exit_code`, so the real loop keeps running.
- Jobs are not copied, because a `Child` (a handle to a running process) cannot be copied. So
  `jobs | cat` lists nothing.
- The current folder is not part of `Shell`: it belongs to the whole process, so a copy cannot hold
  it. It is saved before the builtin runs and put back after, so `cd dir | cat` leaves the folder as
  it was.

Every builtin that `start_piped` runs goes through `run_builtin_isolated`; that covers all
pipelines and all background jobs (`cd /tmp &` does nothing either, like in bash). Because of
that, `start_piped` and `run_piped` only need `&Shell`, a shared borrow, instead of `&mut Shell`.
The function signatures themselves show that a pipeline cannot change the shell: the compiler
would reject any attempt.

**A command that cannot start** in the middle of a pipeline is reported and skipped. The next
command then gets `Stdio::null()` (empty input) instead of the terminal, so it does not hang
waiting for keyboard input.

### Aliases (`expand.rs`: `expand_aliases`, `parse_alias`)

An alias replaces the first word of a command (bash does the same, the teacher checked). The alias
text is parsed with the same grammar, and its words replace the first word:

```rust
cmd.words.splice(0..1, alias_cmd.words);
```

`splice(0..1, new)` removes element 0 and puts all of `new` in its place. `ll src` with
`alias ll='ls -l'` becomes `ls -l src`.

The loop repeats, because an alias can point to another alias (`alias l=ll`). `used` remembers the
names already replaced, and a name is never replaced twice. That makes `alias ls='ls -a'` work: the
`ls` inside is not replaced again, so the real `ls` runs. It also stops `alias a=b` plus
`alias b=a` from looping forever.

The loop is a `while let`:

```rust
while let Some(name) = first_plain_word(&cmd) {
```

`first_plain_word` gives the first word only if it is exactly one unquoted part, so the loop stops
at a quoted first word (`'ls'`), which is how you skip an alias in bash too. It returns an owned
`String` (a copy), because the loop changes `cmd.words` right after, and a borrowed `&str` pointing
into `cmd.words` would not be allowed then.

Three more details:

- `parse_alias` parses the alias text with the same grammar. Only one simple command is accepted;
  an alias with `|`, `;`, `&&`, `||` or `&` in it is refused with an error, because the alias
  would then have to be spliced into the line as text, not into one command.
- Redirects in the alias text are kept: `alias quiet='cmd 2> /dev/null'` works.
- Assignments in the alias text (`alias x='A=1 cmd'`) are dropped. That is a known limit.

### pwd

`pwd` writes `env::current_dir()` to `out`. It has to be a builtin for the same reason as `cd`: only
the shell knows the shell's current folder.

---

## 8. Stage 6: variables

### Storing them (`shell.rs`)

- `vars` holds the values, `exported` holds only the *names* to pass to programs.
- `get_var` looks in `vars` first, then in the environment:

  ```rust
  self.vars.get(name).cloned().or_else(|| env::var(name).ok())
  ```

  `.cloned()` turns `Option<&String>` into `Option<String>`. `or_else` runs the closure only if the
  first lookup gave `None`. `env::var(name).ok()` turns the `Result` into an `Option`.

- `set_var`: if the name already exists in the environment (`HOME`, `PATH`), it is already exported
  in bash, so changing it must reach programs too. `set_var` adds such names to `exported`.

### Why not `std::env::set_var`

The obvious way to export would be to change the shell's own environment with `std::env::set_var`.
In Rust 2024, `set_var` is `unsafe`, because the environment is shared by all threads and changing
it while another thread reads it is undefined behaviour (and the shell does use threads, in
`feed_pipe`). So the shell never changes its own environment. Instead, `spawn` hands the exported
variables to every new program with `.envs(shell.exported_vars())`.

### Using them

| Syntax | Where it is handled |
|---|---|
| `X=1` alone | `run_single`: a command with no words; each assignment goes to `shell.set_var` |
| `X=1 cmd` | `spawn`: `.envs(cmd.assignments)`, only for that program |
| `export X=1`, `export X` | `builtins::export`, calls `shell.export` |
| `$X`, `${X}` | `expand::lookup_var` via `expand_parts` |
| `$?` | `lookup_var`: `shell.last_status.to_string()` |
| `unset X` | `builtins::unset`, calls `shell.unset` |

### Removing them: `unset`

`shell.unset(name)` removes the name from `vars` and from `exported`. That is enough for a variable
the shell made itself. A variable from the environment (`HOME`) is harder: the shell never changes
its own environment (see above), so `env::var("HOME")` would still find it. So the name also goes
into a third set, `removed`:

- `get_var` checks `removed` before falling back to the environment, so `$HOME` is now empty.
- `spawn` calls `env_remove(name)` for every removed name, so programs do not get it either. It
  does this *before* `.envs(exported_vars)`: if the variable is set and exported again later, the
  later call wins and the child gets the new value.
- `set_var` does not treat a removed name as "came from the environment", so `unset HOME; HOME=/x`
  makes a new variable that programs do not see until `export HOME`. Bash behaves the same.

**Empty variables.** `expand_word` follows bash: an unset `$NOPE` without quotes becomes *no
argument at all*, while `"$NOPE"` becomes one empty argument. The difference: a word with a
`Quoted` part never disappears.

**Words with quotes or `$` are not globbed.** Only a word that is entirely unquoted text goes
through `expand_plain`. A word like `"*".rs` or `$X` is glued together from its parts and used as
it is. Bash would still glob the unquoted parts of a mixed word; this simplification is listed in
the README's known limits.

---

## 9. Stage 7: background jobs

### Starting (`exec.rs`: `run_background`)

The grammar marks `cmd &` as a background pipeline. `run_background` starts it with the same
`start_piped` as a normal pipeline, but does not wait:

- The children are stored in `shell.jobs` with a job number (`add_job`).
- In an interactive shell it prints `[1] 12345`: the job number and the process ID.
- The status is 0 right away, like bash.
- The process ID of the last process is stored in `shell.last_background_pid`. `$!` reads it
  (`lookup_var`), so `sleep 100 & kill $!` works. It is an `Option<u32>`: `None` before the first
  background job, which gives an empty `$!`.

Two differences in `start_piped` when `background` is true:

- **stdin is `Stdio::null()`.** A background job should not read the keyboard; the typed lines
  belong to the shell.
- **`process_group(0)`** in `spawn` puts the child into a new process group. Ctrl-C goes only to the
  terminal's foreground group (the shell's group). The background job is in a different group, so
  Ctrl-C no longer reaches it. `process_group` is a safe method from `std::os::unix::process::CommandExt`.

### Collecting finished jobs (`exec.rs`: `reap_jobs`)

When a process ends, the OS keeps a small entry for it (its exit status) until the parent asks
for it with `wait`. Until then the dead process is a **zombie**. A shell that never asks would fill
up with zombies.

`reap_jobs` runs before every prompt (and before each line of `-c` or a script). It must not block, so it uses `try_wait` instead of `wait`:

| `try_wait()` gives | Meaning |
|---|---|
| `Ok(None)` | Still running: keep the job |
| `Ok(Some(status))` | Finished; the zombie is gone now |
| `Err(_)` | Cannot ask (should not happen): treat it as finished |

```rust
let interactive = shell.interactive;
shell.jobs.retain_mut(|job| { ... });
```

`retain_mut` keeps the elements for which the closure returns `true`, and the closure may change
them (`try_wait` needs `&mut Child`). A finished job returns `false`, prints `[1] Done  sleep 3`,
and is removed.

**Why `shell.interactive` is copied out first.** While `retain_mut` runs, `shell.jobs` is borrowed
mutably. The closure cannot also use `shell` as a whole, because the borrow checker allows either
one mutable borrow or any number of shared ones. Copying the `bool` into a local variable before
the call avoids the conflict.

### `jobs` and `wait`

- `jobs` lists `shell.jobs`, always as "Running". A job that finished after the last `reap_jobs`
  is still listed until the next prompt collects it.
- `wait` takes every job out of the list with `drain(..)` and calls the blocking `wait` on each
  child.

**Why job messages only when interactive.** Bash prints `[1] 12345` and `Done` only for a person.
In the tests, those lines would make the output depend on process IDs and timing.

---

## 10. Stage 5: the test script

`tests/run.sh` is a POSIX `sh` script, built on the template from Lecture 14. The core is one
function:

```sh
check() {
    out=$(printf '%s\n' "$2" | "$BIN" 2>&1)
    if [ "$out" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1"; ...; fi
}
```

It feeds the lines in `$2` to the shell through a pipe, captures stdout and stderr together, and
compares them with `$3`. Because the shell prints no prompt when stdin is a pipe, the comparison
can be exact instead of "contains".

**Why a shell script and not Rust tests:**

- The tests must run the compiled binary, and the binary must be swappable. `SHELL_BIN=/bin/bash
  ./tests/run.sh` runs the same tests against bash. Bash fails only the two tests where rshell
  differs on purpose (`.` expansion, and aliases, which bash expands only when interactive). That
  shows the tests describe real shell behaviour, not just whatever rshell happens to do.
- The teacher recommended a script: in a Rust test it is too easy to call internal functions instead
  of the binary.
- External commands (`touch`, `grep`, `sort`) are fine to use, since the shell has to run them
  anyway.

The script makes a temporary folder with `mktemp -d` and known files, and
`trap 'rm -rf "$tmp"' EXIT` removes it however the script ends.

Each test checks behaviour that users depend on, not internals. The teacher warned against many
generated tests that check nothing important; the ten tests cover the commands from the task
(`cd`, `pwd`, `ls`, expansion, pipes, redirects, chaining, `alias`, variables, `&`).

---

## 11. Rust ideas and where they are used

| Idea | Example in the code | File |
|---|---|---|
| Struct holding the state, passed as `&mut` | `Shell` | `shell.rs` |
| `Option` for "maybe no value" | `exit_code: Option<i32>`, `get_var` | `shell.rs` |
| `Result` and `?` | every function that can fail | everywhere |
| Own error enum + `Display` | `ShellError` | `error.rs` |
| `map_err` to add context | `.map_err(\|e\| ShellError::Io(format!("cd: {dir}"), e))` | `builtins.rs` |
| Exhaustive `match` (no `_`) | `ShellError::status` | `error.rs` |
| Slice patterns | `match args { [] => .., [dir] => .., _ => .. }` | `builtins.rs` |
| `let ... else` | `let Some((name, args)) = argv.split_first() else { return 0; };` | `builtins.rs` |
| `if let ... &&` (let chains) | `if let Some(dir) = path.parent() && let Err(e) = ...` | `main.rs` |
| `while let` | the alias loop | `expand.rs` |
| Match guards | `Some(rest) if rest.is_empty() => ..` | `expand.rs` |
| Trait objects `&mut dyn Write`, `Box<dyn Write>` | builtin output, `run_builtin_to` | `builtins.rs`, `exec.rs` |
| Implementing a library's traits | `Completer`, `Highlighter`, `Hinter` | `helper.rs` |
| `Cow<str>` | `highlight` return value | `helper.rs` |
| Closures, `move` | `thread::spawn(move \|\| ...)` | `exec.rs` |
| Returning a closure (`impl FnOnce`) | `write_error` | `builtins.rs` |
| Iterators: `map`, `filter`, `any`, `collect` | `complete_command`, `exported_vars` | `helper.rs`, `shell.rs` |
| `collect()` into `Result<Vec<_>, _>` | expanding all commands of a pipeline | `exec.rs` |
| Ownership moves: `take()` | `child.stdout.take()` | `exec.rs` |
| Borrow rules | copying `interactive` before `retain_mut` | `exec.rs` |
| `&T` vs `&mut T` in signatures | `start_piped(..., shell: &Shell, ...)`: a pipeline cannot change the shell | `exec.rs` |
| Recursion on slices | `match_from` | `expand.rs` |
| `unsafe` + `// SAFETY:` | `sigaction` | `main.rs` |
| Unix-only extension traits | `ExitStatusExt`, `CommandExt`, `PermissionsExt` | `exec.rs`, `helper.rs` |
| `OsString` / `PathBuf` | `history_path` | `main.rs` |
| Derive macros | `#[derive(Parser)]`, `#[derive(Debug, Clone, PartialEq)]` | `parser.rs`, `ast.rs` |
| Unit tests in the same file | `#[cfg(test)] mod tests` | `helper.rs` |

---

## 12. Likely questions

**Why must `cd` be a builtin?**
The current folder belongs to each process. A child that runs `cd` changes only its own folder and
then exits; the shell's folder stays the same. The same goes for `export` and `alias`: they change
the shell's own state.

**What does `.stdout(file)` do?**
The child's file descriptor 1 becomes the open file. The program writes into the file directly; the
shell does not read or copy anything.

**How does a pipe connect two programs here?**
The first child gets `Stdio::piped()` for stdout. Rust creates an OS pipe; the child gets the write
end, and the shell gets the read end in `child.stdout`. The shell `take()`s it and gives it to the
second child as stdin. The data goes from process to process through the kernel.

**Why does the shell survive Ctrl-C but `sleep` does not?**
The shell has an empty SIGINT handler. Handlers are reset to the default by `exec`, so `sleep` has
the default action, which is to die. `SIG_IGN` would be inherited, and `sleep` could not be stopped.

**Why doesn't Ctrl-C kill background jobs?**
They run in their own process group (`process_group(0)`). The terminal sends SIGINT only to its
foreground process group.

**What is a zombie, and how does the shell avoid them?**
A finished process whose exit status nobody has collected yet. `run_piped` waits for all its
children, and `reap_jobs` calls `try_wait` on the background jobs before every prompt.

**Why `try_wait` and not `wait` in `reap_jobs`?**
`wait` blocks until the process ends. The shell must show the prompt while jobs are still running,
so it only asks "finished yet?", which `try_wait` answers without blocking.

**How do `&&` and `||` work?**
They look at `$?` of the previous pipeline: `&&` runs the next one if it was 0, `||` if it was not.
A skipped pipeline keeps the old `$?`.

**What does PEG ordered choice mean, and where does it matter?**
`a | b` takes `a` if it fits and never tries `b`. So longer operators must come first: `"&&"`
before `"&"`, `"||"` before `"|"`, `"2>>"` before `"2>"`, and `redirect` before `word`.

**What is the difference between `@` and `$` rules in pest?**
Both skip no spaces inside. `@` produces one token with no inner tokens; `$` keeps the inner rules'
tokens. `word` is `$` because the parser needs its parts (`plain`, `variable`, quotes).

**Why `$` on `assignment`?**
No spaces may be skipped inside it, so `X = 1` is not an assignment but three words, like in bash.

**Why is `std::env::set_var` not used?**
It is `unsafe` in Rust 2024: the environment is shared between threads. The shell passes exported
variables to each child with `Command::envs` instead.

**`echo '$HOME'` vs `echo "$HOME"`? `echo "*"` vs `echo *`?**
Single quotes keep everything as text: `$HOME`. Double quotes still replace variables: the home
folder. Quotes stop globbing: `"*"` prints `*`, while `*` lists the files.

**Why are the integration tests a shell script?**
They must run the compiled binary and work with any shell binary. A script can only do that; a Rust
test could accidentally call internal functions.

**Why does `run_builtin` take `out: &mut dyn Write`?**
So the same builtin code can write to the terminal, a file (`ls > f`) or a buffer (`ls | grep`)
without knowing which.

**Why does `feed_pipe` use a thread?**
A pipe holds about 64 KiB. Writing a bigger output before the reader runs would block the shell
forever. The thread writes while the shell starts the next command.

**What does `cd /tmp | cat` do?**
Nothing to the shell, like in bash. Bash runs each part of a pipeline in a subshell. rshell runs
the builtin on a throwaway copy of its state (`subshell`) and puts the current folder back
afterwards (`run_builtin_isolated`).

**What happens on `alias ls='ls -a'`?**
The first word `ls` is replaced by `ls -a`. The new first word is `ls` again, but it is already in
`used`, so it is not replaced a second time. The real `ls` runs with `-a`.

**Why are there `expect` calls in `parser.rs`? Isn't that unsafe for user input?**
They check things the grammar guarantees (a `list` always starts with a `pipeline`). Bad input is
rejected by pest before the build functions run, so they can only fail if the grammar and the code
disagree, which is a programming error.
