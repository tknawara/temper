# Explanation — Compute a Git blob identifier

## Reveal, compare, retry

Choose the full implementation for your language from the learner workspace:

```sh
temper solution show --stage s02 --profile python
temper solution show --stage s02 --profile rust
```

These are read-only reveals: assistance is recorded, but your files are not overwritten. With no explicit stage or profile, the solution command uses the workspace's current stage and profile. The stage solution is cumulative, so its initializer still satisfies s01. For less help, `temper hint` always defaults to level 1; it does not advance on repeated calls. `temper hint --level 2 --stage s02` shows hints through level 2, and `--level 3` includes all three.

## Derive the whole algorithm

Read every stdin byte, build `blob ` plus its decimal byte length plus NUL, append the unchanged payload, hash that full representation with SHA-1, render the digest as forty lowercase hex characters, and print it with one LF. No repository lookup or filesystem creation belongs in this route. The final LF is output formatting, not part of the payload or the hash input.

For `hello`, the five payload bytes follow a seven-byte header. The twelve hash-input bytes are:

```text
62 6c 6f 62 20 35 00 68 65 6c 6c 6f
```

Their SHA-1 is `b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0`. Empty input still has the seven bytes `blob 0` plus NUL, giving `e69de29bb2d1d6434b8b29ae775ad8c2e48c5391`. These examples distinguish the algorithm from hashing the payload alone. UTF-8 `é` has two payload bytes, so it needs `blob 2`, regardless of there being one visible character.

## Python walkthrough

`main` keeps the s01 branch and recognizes the exact argument list `["hash-object", "--stdin"]`. `hash_object` reads from `sys.stdin.buffer`, which returns bytes. A plain `sys.stdin.read()` would return decoded text and would introduce assumptions the blob contract does not allow.

The helper isolates the representation rule:

```python
def object_data(payload):
    return b"blob " + str(len(payload)).encode("ascii") + b"\0" + payload
```

`len` measures the bytes object. `str` expresses that integer in decimal; `encode("ascii")` turns its digits into header bytes. `b"\0"` is one byte with value zero. Concatenation preserves the payload unchanged, including embedded NUL, CRLF, or invalid UTF-8. No trim, line splitting, or normalization is needed.

`hashlib.sha1(raw).hexdigest()` returns lowercase hexadecimal text. `print(oid)` supplies the one output LF. It would be wrong to print a Python bytes object and get a `b'...'` debug representation. The function returns 0 after success, while the existing outer exception boundary reports errors separately. The hash route never calls `init_repo` or inspects `.git`, so it works in an empty directory.

## Rust walkthrough

The reference imports `std::io::Read` so it can call `read_to_end` on locked stdin. It reads into `Vec<u8>`, an owned sequence of arbitrary bytes. `read_to_string` would reject some legal blob payloads and is therefore not an interchangeable convenience.

The core representation construction is:

```rust
let mut raw = format!("blob {}\0", payload.len()).into_bytes();
raw.extend_from_slice(&payload);
```

The formatting placeholder produces a decimal number. The string contains only ASCII header characters and NUL, so `into_bytes` yields precisely the intended header bytes. `extend_from_slice` appends the payload without decoding it. The vector length used for the header is the payload's length, not the eventual raw object's length.

`sha1::{Digest, Sha1}` provides the maintained implementation and the trait exposing the digest operation. `Sha1::digest(&raw)` hashes the raw bytes; `format!("{:x}", ...)` formats the result as lowercase hex. `println!` emits the identifier and LF. The `Result` return and `?` on reading preserve error propagation, and the outer `main` converts errors to stderr plus nonzero exit status. The unchanged `init` branch continues to work.

An incremental hasher could receive header bytes and payload bytes separately and produce the same digest; concatenating them is not a mathematical requirement. What matters is their exact order and content. The provided reference keeps a complete raw representation, which will also be useful for compression in s03.

## Diagnose by the first incorrect boundary

Compare your program with the solution in this order: input read, byte count, header bytes, payload preservation, digest rendering, final newline. Do not change several boundaries at once merely because the digest looks different. A wrong digest is a symptom of either wrong input bytes or a wrong hashing/rendering operation.

If `hello` and `hello` plus LF produce the same result, look for trimming or line-based reading. Their correct headers are `blob 5` and `blob 6`; their example digests differ. If `ff` cannot enter your program, find an unnecessary text decode. If the correct hash prints alongside a debug sentence, stdout still violates the contract. If empty input fails, check that you hash a header even when the payload length is zero.

Close the reference and re-derive the seven header bytes for empty input. Then select a binary edge case and explain what must remain unchanged before running `temper test` from the learner workspace. Any manual filesystem experiment belongs in a disposable scratch directory, not Temper's own `.git`. SHA-1 here is a compatibility choice; a matching digest is not proof of authenticity or a claim that collisions are impossible.
