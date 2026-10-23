# Stage 1 solution walkthrough — deliberately revealed

The full cumulative implementations are in solutions/python/s01/main.py and solutions/rust/s01/src/main.rs. They first check the entire argument list, which prevents an extra filename or flag from being silently ignored. The usage path writes the fixed ASCII diagnostic to stderr and returns 2. Neither implementation contains the stage 2 unframe behavior.

For a valid command, the solution reads sys.stdin.buffer to EOF. The result is a bytes object; its elements carry their original numeric byte values. It then writes that object through sys.stdout.buffer. There is no character codec and no line-oriented operation between the streams. A zero-length bytes object writes no output and still returns success.

The Rust version uses `Read::read_to_end` into `Vec<u8>` and `Write::write_all` on locked standard streams. It avoids `String`, UTF-8 decoding and `println!` for payload output. `write_all` handles short writes rather than assuming one `write` publishes the whole buffer.

Reading all bytes is simple and sufficient for the stated 65,537-byte domain. A large-file copier would need a different memory policy, but the observable byte contract would be the same. The implementation opens no files and has no working-directory side effects. The append-newline and CRLF-normalizing mutants demonstrate why apparently convenient text operations are incompatible with this contract.

Self-check answer: stdin hex 41 00 ff 0d 0a produces precisely those five stdout bytes. Neither NUL nor LF terminates the stream; only EOF does.
