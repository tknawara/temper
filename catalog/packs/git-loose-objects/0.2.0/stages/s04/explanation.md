# Explanation — Read stored blob bytes

## Read the solution as a data-flow diagram

The complete solution is a cumulative snapshot: initialization and object writing remain because this stage extends the tool rather than replacing it. Focus first on `cat_object`, then follow the dispatcher and top-level error handling. The reader reverses the writer's transformations:

`identifier → validated fanout path → compressed bytes → raw representation → payload → stdout`

Each arrow has a different job. Path validation is about allowed addresses, decompression is about storage encoding, and splitting removes metadata. None requires interpreting the payload as text. Stage 04 assumes valid blob headers and matching identities for successful objects; the stricter integrity guarantees arrive in stage 05.

## Python walkthrough

`re.fullmatch(r"[0-9a-f]{40}", oid)` validates the complete argument. A substring match would be insufficient: a valid-looking prefix followed by path syntax must fail too. Validation precedes `oid[:2]` and `oid[2:]` being used in the path. `Path.read_bytes()` preserves compressed bytes and raises an `OSError` for failures such as a missing object.

`zlib.decompress(encoded)` returns the raw Git representation. It does not remove the object header. The solution's `raw.split(b"\0", 1)` performs at most one split, so assigning its two results separates the header from the entire payload. If no separator exists, unpacking fails with `ValueError`; the error path catches it. The lesson's `partition` fragment is an alternative mechanism that makes the missing-separator check explicit. Neither approach should split on every NUL.

The header is deliberately not interpreted in this stage's solution. That is a teaching boundary, not a claim that arbitrary decompressed bytes are trustworthy. The final call uses `sys.stdout.buffer.write(payload)`. It neither appends a newline nor creates a textual bytes representation. `return 0` makes an empty payload a successful operation.

The command dispatcher recognizes exactly the expected argument shape. The outer exception handler sends filesystem, parsing, and zlib failures to stderr and exits 1. Because these failures occur before the output call, missing objects and malformed identifiers do not contaminate stdout. Never print a “reading object...” banner on the data channel.

## Rust walkthrough

The identifier check combines a byte length of forty with an ASCII digit-or-lowercase-a-through-f predicate. After that succeeds, string slices `&oid[..2]` and `&oid[2..]` are safe: the accepted string consists entirely of single-byte ASCII characters. Validation is doing both protocol work and establishing the precondition for byte-offset slicing.

`fs::read` yields a `Vec<u8>`. The solution uses `Decompress::new(true)`, where `true` selects zlib-header handling. Its loop offers the remaining input and a fixed-size output chunk to the decoder. `total_in` and `total_out` are cumulative counters, so subtracting the previous output count gives the number of newly produced bytes. Append only that portion of the chunk; appending the entire buffer would add unused bytes to the object.

On `Status::StreamEnd`, this stage stops decoding. A nonterminal iteration that consumes no input and produces no output is rejected rather than looping forever. Stage 05 adds the requirement that stream completion consume every input byte. Do not assume the stage-04 solution already implements that stronger contract.

`position` finds the first zero byte. `ok_or(...)?` converts a missing position into the function's error return. The payload slice borrows the remainder of `raw`; it needs no separate owned vector. `io::stdout().lock().write_all(payload)?` preserves the slice and propagates output errors. The `Write` trait provides `write_all`; importing it is necessary even though the receiver is stdout.

## Trace three boundary cases

For `blob 5\0hello`, the first NUL is at zero-based byte index 6. Returning the slice beginning at index 7 yields five bytes, not the header or delimiter. For `blob 0\0`, the same index arithmetic yields an empty slice, which is a legitimate result. For `blob 4\0A\0B\n`, the slice includes the second NUL and final newline. Their values are data, not additional parsing instructions.

If a direct terminal run seems to glue your prompt to the result, inspect captured bytes rather than “fixing” the formatting. A missing final newline is exactly right for a stored payload without one. Conversely, stripping a stored newline is data loss.

## Compare, close, retry

Reveal the full snapshot with `temper solution show --stage s04 --profile python` or `temper solution show --stage s04 --profile rust`. This records assistance and does not overwrite your files. Compare one decision at a time: identifier validation, first-separator handling, output API, and error channel. You do not need to adopt the reference's variable names or exact structure.

Close the solution and explain why each intermediate value is bytes or text. Rebuild your own missing operation from that explanation. Then use `temper test` in your learner workspace and add a case with an embedded NUL or invalid UTF-8 payload. In a disposable repository, compare the original and returned bytes, not their terminal appearance. The invariant to explain is: a successful read returns exactly the stored payload, while a missing object or malformed identifier returns no payload and an explicit failure.
