# Explanation — Initialize a repository

## Open the complete implementation deliberately

From the Temper learner workspace, choose the language you are using:

```sh
temper solution show --stage s01 --profile python
temper solution show --stage s01 --profile rust
```

These commands reveal the complete cumulative solution for this stage and its explanation. They record assistance; they do not overwrite your implementation. Without explicit stage or profile options, the solution command uses your workspace's current stage and profile. For a smaller nudge, `temper hint` always defaults to level 1; repeated calls do not advance it. `temper hint --level 2 --stage s01` shows hints through level 2, and `temper hint --level 3 --stage s01` includes all three. Work through the reference's decisions rather than copying the file and assuming the exercise is understood.

## The complete algorithm and its invariant

Initialization recognizes the `init` command, creates `.git/objects` and `.git/refs/heads`, then writes `.git/HEAD` only if it is missing. New HEAD bytes are exactly `ref: refs/heads/main` followed by one LF. No branch file and no object are created. Success exits with code 0.

The invariant is “add missing setup without replacing established state.” It is tempting to equate initialization with resetting everything to a default. That would be a different operation. HEAD may already name a branch other than main, and objects may already contain valuable data. A repeated initialization must preserve both.

HEAD is symbolic: its `ref: ` prefix points to a reference name. The named branch need not exist yet because no commit has been made. An empty branch file would not solve that absence; it would merely introduce an invalid value where a commit identifier should eventually go.

## Python walkthrough

`main` takes `sys.argv[1:]`, dropping the script filename, and dispatches the exact argument list `["init"]` to `init_repo`. That keeps command selection separate from filesystem operations. Unsupported commands have their own diagnostic path; the contract's success requirement concerns valid initialization.

`init_repo` starts from `Path(".git")`. This is relative to the process's current directory, not to the script's location. That distinction lets Temper execute source from one location against a disposable repository in another.

The two `mkdir(parents=True, exist_ok=True)` calls create the desired directory paths. `parents=True` allows the missing `.git` and `refs` parents to be created. `exist_ok=True` accepts a directory that is already present; it is not a blanket instruction to suppress permission errors or treat a conflicting regular file as a directory.

The remaining decision is deliberately separate:

```python
head = root / "HEAD"
if not head.exists():
    head.write_bytes(b"ref: refs/heads/main\n")
```

The byte literal makes the final LF explicit and avoids text newline conversion. `write_bytes` would replace an existing file, so the condition is essential to the sequential preservation rule. `init_repo` returns 0; `SystemExit(main())` converts that return value to the process exit status. The outer exception handler reports filesystem errors on stderr and exits nonzero instead of pretending setup succeeded.

## Rust walkthrough

`run` reads command arguments, skips the executable name, converts arguments to strings, and matches the `init` shape. Invalid string conversion and unsupported commands are errors. `init_repo` returns a `Result<()>`: either success without a value, or an error that the caller can propagate.

`fs::create_dir_all` serves the recursive-directory role. Each `?` says “continue with success, but return this error immediately if the operation failed.” This prevents the function from claiming success after an incomplete setup.

The HEAD decision mirrors Python:

```rust
if !Path::new(".git/HEAD").exists() {
    fs::write(".git/HEAD", b"ref: refs/heads/main\n")?;
}
```

`b"..."` is a byte-string literal; `\n` contributes one LF byte. `Ok(())` completes the successful initializer. At the outer boundary, `main` prints any error with `eprintln!` and exits 1. Reaching the end normally gives the required successful exit code 0.

Neither reference uses the source file's directory to find the repository. Neither implements ancestor discovery, bare repositories, worktrees, configuration, or automatic repairs. Those omissions are the exercise boundary, not missing work.

## Trace a rerun and compare your approach

Suppose the object database contains a marker and HEAD names `refs/heads/practice`. On the second run, both directory calls accept existing directories; the HEAD condition is false; no file contents are written. The marker and HEAD survive. An implementation that always writes main passes a fresh-directory example and fails this rerun, which is why a happy-path result alone is weak evidence.

Use only a fresh temporary directory for manual experiments. Temper's learner workspace has its own real `.git`; do not modify it to test your initializer. Keep a launcher pointing at the absolute learner source or built executable, then change the command's working directory to scratch as shown in the lesson.

After reading the reference, close it and write three decisions in your own words: create missing directories, preserve existing HEAD, and return success only after required work succeeds. Compare your implementation against those decisions. Then use `temper test` from the learner workspace and explain any failing case before changing code. The existence check followed by a write is sufficient for this sequential exercise; it does not promise atomicity against simultaneous writers or crash recovery.
