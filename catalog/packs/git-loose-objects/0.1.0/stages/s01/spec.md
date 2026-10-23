# s01 — Initialize a repository

Budget: about 20 minutes; splitting over evenings is expected.

Implement `tinygit init` in the current working directory. Create `.git/objects`, `.git/refs/heads`, and `.git/HEAD`. A new HEAD contains exactly `ref: refs/heads/main\n`. Return exit code 0. Repeating init preserves an existing HEAD and existing object bytes. stdout is unspecified. This pack operates at the current directory, without ancestor discovery, worktrees, config processing or bare repositories.

Completion: pass this stage and every predecessor, add one edge case, and explain the invariant. All later stages preserve earlier valid behaviour.
