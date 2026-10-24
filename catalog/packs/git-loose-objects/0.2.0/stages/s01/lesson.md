# Initialize a repository

## A workshop, not a website

Imagine keeping a recipe in `soup.txt`. Yesterday it was good. Today you changed three ingredients and cannot remember which change spoiled it. Saving `soup-final-really-final.txt` works briefly, but names soon stop explaining what happened. Version control records states of a project so you can compare them, recover earlier work, and understand a sequence of changes.

Git is one version-control program. GitHub is a service that can host Git repositories and add collaboration tools; it is not required to use Git. You can use Git entirely on your own computer, without an account or network. This course builds a much smaller program, TinyGit, that understands one part of Git's storage format. It will store file contents, not implement commits, checkout, merging, or a GitHub connection.

Think of this stage as setting up a workshop. Working files are the material on the bench; `.git` is the workshop's record cabinet. This metaphor helps separate everyday files from bookkeeping, but a real Git repository is not just a cabinet of backup copies. Later you will see how it identifies stored data by its contents.

## Five names that mean different things

The **working directory** is the directory in which a command runs. Relative paths such as `.git/HEAD` start there. In normal Git usage, a working tree is the collection of checked-out project files. TinyGit deliberately uses only the current directory: it does not walk up to find a parent's repository.

A **repository** is the stored version-control data and its organization. In the ordinary layout used here, that data lives under `.git`, beside the working files. A leading dot makes a name hidden from some directory listings; it does not make the directory magical or protected. Temper's own workspace has real Git metadata too. We will distinguish those repositories before experimenting.

The **object database**, `.git/objects`, stores objects: byte sequences with a type and an identity. A byte is a unit of eight bits, capable of representing a number from 0 through 255. Text files use sequences of bytes to encode characters; objects can also contain data that is not text. For now the database is an empty directory. Your initializer must not delete anything already stored there.

A **reference** is a name that leads to an object identifier. A branch is a movable reference normally naming the latest commit in one line of development. A commit describes a saved project state and its history; we will not create commits in this pack. Branch reference files live under `.git/refs/heads`, so the branch `main` would normally use `.git/refs/heads/main`.

**HEAD** tells Git which line of development is currently selected. It is not the same thing as a branch, an object database, or the working files. HEAD can have other forms in full Git; the form we create is a *symbolic reference*: it names another reference rather than directly containing an object identifier.

## A branch can have a name before it has a commit

A newly created HEAD contains this line:

```text
ref: refs/heads/main
```

There is one line-feed byte after `main`. In programming notation the exact bytes are `b"ref: refs/heads/main\n"`; `\n` describes that one byte, not a backslash followed by the letter n. The `ref: ` prefix tells Git to interpret the rest as a reference name. Follow the arrows: HEAD names `refs/heads/main`; that branch will eventually name a commit. Immediately after initialization there is no commit, so the second arrow has no destination yet.

This is called an **unborn branch**. It is not a broken repository. We know what to call the future line of development, but have not saved its first state. Creating a fake empty `refs/heads/main` file would not supply a valid commit. Leave that file absent. Likewise, do not invent an empty object just to fill the database.

After a successful first initialization in an empty directory, the meaningful layout is:

```text
.git/
  HEAD                 contains: ref: refs/heads/main + LF
  objects/             empty directory
  refs/
    heads/             empty directory; no main file yet
```

LF means line feed, the newline byte. The annotations on the right explain the layout; they are not filenames or file contents.

## Two repositories: keep the real one safe

Your Temper learner workspace is itself managed using Git. Its `.git` belongs to the outer learning workflow. TinyGit exercises need a separate, disposable directory with an inner `.git`. Never remove, rewrite, or experiment on `.git/HEAD` in your Temper workspace. The fact that both directories have the same name is precisely why this boundary matters.

Run `temper test`, `temper hint`, and `temper submit` from the learner workspace. Use a fresh scratch directory for manual TinyGit commands. The following Linux shell pattern makes the boundary visible. First, from the Python learner workspace, define a launcher that remembers the absolute source path:

```sh
learner="$PWD"
tinygit() { python3 "$learner/main.py" "$@"; }
```

`$PWD` is the shell's current-directory value. Quotes keep paths containing spaces together. The shell function named `tinygit` starts Python on your file, and `"$@"` forwards each argument unchanged. The source stays in the workspace while relative filesystem operations happen wherever the function is called. This does not install a new command globally.

For Rust, first build a local executable from the learner workspace, then define the alternative launcher:

```sh
cargo build --locked --target-dir target
learner="$PWD"
tinygit() { "$learner/target/debug/tinygit" "$@"; }
```

`cargo build` compiles the Rust project. `--locked` uses the dependency versions recorded in `Cargo.lock`, and `--target-dir target` puts the build output in the workspace's `target` directory; the ordinary debug executable is `target/debug/tinygit`. Re-run this build command after editing Rust before using the manual launcher again. Do not change directory and assume `./tinygit` still points at your program. `temper test` performs a separate build of a captured snapshot, so it does not create or refresh this local debug executable.

Now run this group in the same shell:

```sh
(
  scratch=$(mktemp -d)
  cd "$scratch" || exit 1
  pwd
  tinygit init
  cat .git/HEAD
  printf 'ref: refs/heads/practice\n' > .git/HEAD
  tinygit init
  cat .git/HEAD
)
```

Parentheses start a subshell, so leaving this group returns you to your original directory automatically. `mktemp -d` creates a fresh temporary directory; `-d` requests a directory rather than a file. `$(...)` captures the printed path. `cd` enters it, and `|| exit 1` stops the group if entering fails. `pwd` prints the location so you can see you are not in the learner workspace. The temporary path varies; no particular path is expected.

`cat` prints a file's contents. `printf` emits exactly the stated text, interpreting `\n` as LF. `>` redirects that output into a file, replacing its contents. That replacement is intentional **only inside this newly created scratch directory**. The first `cat` prints `ref: refs/heads/main`; the second must print `ref: refs/heads/practice`. Initialization's own stdout is unspecified, so extra initialization messages are not an error. The scratch directory is left available for inspection; no deletion command is needed.

## Idempotence: setup without amnesia

An operation is **idempotent** when repeating it leaves the established result unchanged. Creating a missing directory and accepting an existing directory fits this idea. Replacing HEAD with a default every time does not: after the experiment selects `practice`, another initialization would silently forget that selection.

Trace the second run as three decisions. Does `.git/objects` already exist? Keep it and everything inside. Does `.git/refs/heads` already exist? Keep it too. Does HEAD already exist? Leave its bytes alone, even if they differ from the default. Only a missing HEAD gets the initial line. This is preservation, not a request to validate or repair the meaning of existing state.

The distinction is small enough to miss in code: a directory helper that tolerates existing directories does not make an unconditional file write safe. Separate those two decisions. This exercise does not promise crash recovery or safe races between simultaneous initializers; do not confuse a successful sequential rerun with those stronger guarantees.

## Plan your implementation and diagnose the first failure

Start by recognizing the `init` command, then create the two directory paths using a recursive creation API. Recursive means missing parent directories are created too. Python's `Path.mkdir` has `parents=True` and `exist_ok=True`; Rust's filesystem module has `create_dir_all`. These APIs still report real failures, such as a regular file occupying a directory path. Do not hide every exception as though it meant “already exists.”

Next, inspect whether HEAD exists and write the exact default bytes only if it is absent. Keep the initializer relative to the current working directory. Return success only after these operations succeed. An exit code is the numeric result a process gives its caller: 0 means success here. Diagnostic messages belong on standard error, the separate output channel for problems; this stage does not prescribe success text on standard output.

If the layout is missing, first check the working directory, not the spelling of every API. If the first run passes but the second fails, inspect the unconditional writes. If HEAD looks right on screen but a byte comparison fails, check for a missing LF, an extra LF, or a literal `\\n`. If the branch reference file exists in a fresh scratch directory, ask which line of your code invented it.

## Predict, then explain

**Question:** HEAD already says `ref: refs/heads/practice`, but `.git/refs/heads/practice` does not exist. Should another `init` replace HEAD, create an empty branch file, or preserve it?

**Answer:** Preserve it and do not invent the branch file. A named branch without a commit is allowed, and initialization is not a command to switch branches. Replacing the name would lose existing state; creating an empty reference would not create a commit. The invariant is “missing setup is added; existing facts survive.” Try a second safe scratch experiment that puts an ordinary marker file under `.git/objects` before rerunning init. Its bytes should survive too, even though it is only a marker, not a valid Git object.

## Your implementation contract

Implement `tinygit init` in the current working directory. Create `.git/objects`, `.git/refs/heads`, and `.git/HEAD`. A new HEAD contains exactly `ref: refs/heads/main\n`. Return exit code 0. Repeating init preserves an existing HEAD and existing object bytes. stdout is unspecified. This pack operates at the current directory, without ancestor discovery, worktrees, config processing or bare repositories.

## Work, hints, and a full solution

Back in your learner workspace, use:

```sh
temper test
temper hint
temper hint --level 2 --stage s01
temper hint --level 3 --stage s01
temper solution show --stage s01 --profile python
temper solution show --stage s01 --profile rust
temper submit
```

`temper test` checks your current implementation. `temper hint` always defaults to level 1 for your current stage; repeating it does not advance the hint level. `temper hint --level 2 --stage s01` shows hints through level 2, including concrete snippets. `temper hint --level 3 --stage s01` includes all three hints and integration guidance. `--stage s01` selects this lesson. Choose the solution command for your language when you want the complete reference implementation and walkthrough; without explicit stage or profile options, it uses your workspace's current stage and profile. Revealing a solution records assistance but **does not overwrite your files**. Compare one decision at a time, close the reference, and try that decision again yourself. Submit only when you are ready to record your attempt. Opening a later page does not advance your recorded stage.

## Further reading, not required homework

[Pro Git: Git References](https://git-scm.com/book/en/v2/Git-Internals-Git-References) expands the distinction between HEAD, branches, and other references. You already have the concepts needed for this stage; the link is for curiosity, not a missing instruction.
