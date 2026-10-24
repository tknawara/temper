# s02 — Compute a Git blob identifier

Budget: about 30 minutes; splitting over evenings is expected.

Add `tinygit hash-object --stdin`. Read stdin as arbitrary bytes. Construct `blob ` + ASCII decimal byte length + one NUL byte + payload. Print the lowercase SHA-1 hexadecimal digest of those constructed bytes followed by one LF. Exit 0. This command works outside a repository and creates no files. Use a maintained SHA-1 library; implementing cryptography is not this exercise. SHA-1 is required for this format subset, not recommended as a new security primitive.

Completion: pass this stage and every predecessor, add one edge case, and explain the invariant. All later stages preserve earlier valid behaviour.
