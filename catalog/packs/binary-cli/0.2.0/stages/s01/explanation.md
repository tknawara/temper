# Stage 1 solution walkthrough — deliberately revealed

The full cumulative implementations are in solutions/python/s01/main.py and solutions/rust/s01/src/main.rs. They first check the entire argument list, which prevents an extra filename or flag from being silently ignored. The usage path writes the fixed ASCII diagnostic to stderr and returns 2. Neither implementation contains the stage 2 unframe behavior.

For a valid command, the solution reads sys.stdin.buffer to EOF. The result is a bytes object; its elements carry their original numeric byte values. It then writes that object through sys.stdout.buffer. There is no character codec and no line-oriented operation between the streams. A zero-length bytes object writes no output and still returns success.

The Rust version uses `Read::read_to_end` into `Vec<u8>` and `Write::write_all` on locked standard streams. It avoids `String`, UTF-8 decoding and `println!` for payload output. `write_all` handles short writes rather than assuming one `write` publishes the whole buffer.

Reading all bytes is simple and sufficient for the stated 65,537-byte domain. A large-file copier would need a different memory policy, but the observable byte contract would be the same. The implementation opens no files and has no working-directory side effects. The append-newline and CRLF-normalizing mutants demonstrate why apparently convenient text operations are incompatible with this contract.

Self-check answer: stdin hex 41 00 ff 0d 0a produces precisely those five stdout bytes. Neither NUL nor LF terminates the stream; only EOF does.

## Read the Python version as three decisions

The program name lives at `sys.argv[0]`, so `sys.argv[1:]` is the list to compare with `["copy"]`. Comparing the entire list matters: checking only its first element would accept `copy extra`. The usage diagnostic is a bytes literal ending in `\n`; that LF belongs to the diagnostic contract, not to the payload. Returning an integer from a helper is not itself a process exit: the top-level `SystemExit` hands the result to the operating system.

The next decision is representation. `sys.stdin.read()` would return text, whereas `sys.stdin.buffer.read()` returns bytes. A bytes object's length counts bytes; no character decoding has happened. The last decision is publication: `sys.stdout.buffer.write(raw)` writes that object as data. `print(raw)` would print Python's description of it, such as a `b'...'` representation, and add a newline. It is not an alternative spelling of the same operation.

## Read the Rust version as ownership of bytes

`Vec<u8>` is a growable collection of unsigned byte values. `read_to_end` appends the input into it until EOF, so starting with an empty vector ensures there is no unrelated prefix. Importing `Read` and `Write` brings their methods into scope. Locking stdin or stdout gives access to the standard stream for the operation; it does not turn the data into text.

`write_all(&raw)` borrows the existing bytes rather than formatting or cloning them. The ampersand gives the writer access to the buffer without transferring ownership. A plain `write` may successfully transfer only a prefix; `write_all` continues until all bytes are sent or an I/O error occurs. The `?` operator propagates such an error through the `io::Result` return type. That is distinct from intentionally returning usage status 2 for invalid arguments. The exercise excludes OS I/O failures, but the code still handles them rather than silently pretending a failed write succeeded.

## Compare, close, retry

Use `temper solution show --stage s01 --profile python` or `temper solution show --stage s01 --profile rust` to display the relevant full source. This records a reveal without replacing your implementation. Find the earliest place where your code chooses a different representation or output API; copying the whole file would hide that useful discovery.

Close the reference and explain the path of input `41 00 ff 0d 0a` in your own words. Then retry with just `41` and with empty input. Capture stdout and stderr separately and inspect the exit status immediately. If an unwanted `0a` appears, search for printing. If `ff` causes a decode error, search for a text read or conversion to `String`. If the final LF disappears, search for line splitting or trimming. If `copy extra` succeeds, revisit the whole argument list. Each observation points to a specific decision rather than a mysterious “binary data” failure.
