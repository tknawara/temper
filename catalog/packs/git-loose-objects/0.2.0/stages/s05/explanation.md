# Explanation — Detect corrupted objects

## What changed from stage 04?

The reader still returns exactly the payload for a valid object. The change is its permission to do so: decompression alone no longer authorizes publication. Read `cat_object` from top to bottom and locate five boundaries: address validation, stream completion, header syntax/type, length agreement, and identity agreement. The stdout write belongs after all of them.

The complete solution is a cumulative snapshot. Earlier commands remain intact. Reveal it with `temper solution show --stage s05 --profile python` or `temper solution show --stage s05 --profile rust`. Revealing records assistance but does not overwrite your files. Use this walkthrough to understand the control flow, not as a reason to copy code you cannot explain.

## Python: distinguish decoder state from returned data

The reference replaces the one-shot decompressor with `zlib.decompressobj()`. It obtains candidate raw bytes using `decompress(encoded)` and `flush()`. Flushing buffered output is not proof of a complete stream: that proof is `decoder.eof`. A truncated stream can yield raw bytes yet never set that flag.

The next condition rejects a false `eof`, any `unused_data`, or any `unconsumed_tail`. These attributes answer different questions. `unused_data` contains bytes after a finished stream and catches both appended rubbish and concatenated streams. `unconsumed_tail` is compressed input deferred because of an output limit. This implementation does not supply a maximum output length, but checking the attribute still makes the accepted state explicit. If you introduce output-limited decoding, you must feed deferred input back into the decoder before deciding the stream is complete; do not mistake it for trailing garbage.

After the first-NUL split, `re.fullmatch(rb"blob (0|[1-9][0-9]*)", header)` operates on bytes. The `rb` literal makes a raw bytes pattern. Whole-header matching rejects unsupported types, signs, spaces after the count, and leading zeroes. Only then does `int(header[5:])` interpret the decimal count. The offset five skips the fixed prefix `blob `; it is not an offset into an arbitrary unchecked header.

Comparing that count with `len(payload)` measures bytes because payload remains a bytes value. `hashlib.sha1(raw).hexdigest()` then hashes the actual decompressed representation, not a reconstructed equivalent. Its comparison with `oid` catches a well-formed blob placed at another blob's address. The final binary stdout write is reachable only after every condition passes.

The top-level handler catches filesystem errors, value/parsing errors, and zlib errors. A missing NUL makes the two-value unpacking fail; an invalid compressed checksum can raise `zlib.error`; an explicit invariant violation raises `ValueError`. All reach the same failure channel without needing identical diagnostic wording.

## Rust: explicit stream accounting and borrowed payload

The low-level decoder loop retains the stage-04 structure but strengthens its completion branch. `Status::StreamEnd` is accepted only when `decoder.total_in() as usize == encoded.len()`. Completion without full consumption leaves trailing bytes, which this contract rejects. A second valid stream is trailing input too; restarting the decoder would quietly change the contract.

The input slice begins at the previous cumulative input count. Each output chunk is appended only through the newly produced length, computed from the change in `total_out`. Both counters matter for progress: a call can consume input without producing output, or produce output without consuming more input. Reject only a nonterminal step where neither changes. This avoids an infinite loop on incomplete data without wrongly rejecting a legitimate intermediate step.

After locating the first NUL, both `header` and `payload` borrow slices of `raw`. The header parser strips the exact byte prefix `b"blob "`. It rejects an empty length, any non-ASCII digit, and any multi-digit length beginning with zero. `std::str::from_utf8(length)?.parse()?` is safe to attempt after the ASCII digit check; the fallible integer parse still matters because an arbitrarily long digit string may not fit `usize`. Overflow is a rejected object, not permission to wrap a count.

The payload-length comparison uses the borrowed slice length. `Sha1::digest(&raw)` covers the header and separator as well as payload; formatting with `{:x}` produces the lowercase hexadecimal form used by the requested address. The final `write_all` uses the borrowed payload directly. There is no need to clone it merely to delay output: keeping `raw` alive keeps its slice available.

## Why the checks cannot replace one another

Use these counterexamples when reviewing your implementation. For cases described as “under its own address,” compute that address from the exact malformed raw representation; doing so deliberately makes the identity check pass.

- A truncated compressed trailer can leave the full raw object available. Header, length, and hash might look fine, but the decoder has not completed its stream. Check completion before trusting those bytes.
- A complete stream followed by `X` contains an unchanged valid inner object. Its hash still matches. Only input-consumption checking detects the extra stored byte.
- `blob 05\0hello` compressed under its own address has a matching numeric length and hash. Canonical syntax rejects the leading zero.
- `tree 5\0hello` compressed under its own address has a complete stream and matching identity. The supported-type requirement rejects it; this is a blob-only tool.
- `blob 6\0hello` compressed under its own address has canonical syntax and matching identity. The payload count rejects it.
- `blob 5\0jello` stored at the address of `blob 5\0hello` passes stream, syntax, and length checks. The requested-identity check rejects it.
- A representation with no NUL has no defined header/payload split. Fail at that boundary instead of guessing a fixed header width.

These cases isolate invariants; a real corrupt file may violate several at once. The contract does not require a diagnostic taxonomy or a particular first error message. It does require failure status, nonempty stderr, and zero stdout bytes for every rejected object.

## Why output is the final step

A downstream consumer can receive bytes as soon as you write them. Exiting with an error later cannot retract those bytes. Holding the candidate representation in memory is a simple fit for the bounded local fixtures and permits all checks before the first payload write. In Rust, borrowing avoids a second payload allocation. In either language, keep progress messages off stdout.

This protects the validation boundary, not every imaginable I/O failure. If a valid object's final output write itself fails partway, ordinary stdout is not a transactional storage system. Likewise, the exercise does not add production decompression quotas or hostile-filesystem defenses. Do not claim stronger guarantees than the implementation supplies.

## A useful comparison and retry workflow

First compare only stream handling with the reference. Explain why completion and input consumption are distinct. Next compare header grammar and overflow handling. Finally point to the exact bytes hashed and the single successful output operation. If your code has several stdout writes along the decoding path, fix that control flow rather than merely adding another late error condition.

Close the reference and reconstruct one check from its counterexample. Use `temper test` in your learner workspace afterward. Add an edge case that distinguishes two checks, such as a canonical-looking wrong length at its own matching address, rather than only random broken compressed bytes. For your explanation, state both why the target gate fails and why earlier gates pass.

Passing these checks establishes integrity relative to the requested identifier and this format. It does not establish who authored the bytes, who approved the identifier, or whether content is safe to execute. SHA-1 is used for the specified Git compatibility, not as a collision-free or modern authenticity mechanism. Full Git includes trees, commits, references, packfiles, and additional trust questions that this loose-blob exercise intentionally leaves outside its boundary.
