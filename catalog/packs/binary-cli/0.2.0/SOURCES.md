# Sources, originality, and scope

This original exercise defines its own tiny frame format. It does not claim compatibility with a network or file protocol. Lesson prose, worked examples, cases, reference solutions, and diagrams were authored for this pack. The diagnostic SDK follows the structured-evidence patterns of the author-temper-exercise example pack, adapted to bounded byte excerpts and distinct infrastructure errors.

Primary Python documentation consulted on 2026-10-19:

- https://docs.python.org/3/library/sys.html#sys.stdin — the buffer attribute exposes binary standard streams. This informs the Python hints and solutions.
- https://docs.python.org/3/library/io.html#binary-i-o — binary streams avoid encoding and newline translation; high-level buffered I/O handles low-level retries. This informs stage 1.
- https://docs.python.org/3/library/stdtypes.html#int.from_bytes — explicit big-endian unsigned interpretation. This informs stage 2.

The lesson pages contain every required explanation offline. These references are optional; no external resource loads during practice. No course or commercial assessment text was copied.

## Supported subset

Linux x86_64, including WSL2 (actual environment is in the qualification receipt). Python 3.9+ and Rust standard-library profiles are supplied; both are required by the full author qualification matrix. Finite stdin, closed by the producer, with at most 65,537 bytes is the exercise input domain. `copy` preserves the input. `unframe` extracts exactly one payload with a two-byte unsigned big-endian length. The payload can contain any byte value and can be empty. Errors and output streams are byte-exact.

## Exclusions and trade-offs

No frame encoder, concatenated frames, filenames, networking, text transcoding, interactive prompts, async I/O, unbounded streaming, memory benchmark, partial OS writes, broken-pipe recovery, or OS permission-error handling. Read-all buffering is a deliberate choice for this small input domain. No source-code structure is graded. Filesystem checks cover the fresh per-case working directory, not a security sandbox.

## Reproducibility

The build adapter copies and byte-compiles main.py into a separate artifact, or builds Rust with `cargo rustc --locked --offline --release --bin bytepipe` and an external target directory. Diagnostic remapping is an additional compiler argument, not a replacement for configured Rust flags. Each Rust snapshot has its own manifest and lockfile; it uses no external crates. Neither build may mutate the source snapshot. The tester uses only public argv/stdin/stdout/stderr/exit-status/filesystem observations. Golden small frames are literal bytes; generated boundaries use arithmetic separate from Python's `int.from_bytes` and Rust's `u16::from_be_bytes`. The independent oracle compares both profiles with POSIX cat and literal frames checked with `struct.unpack`. Its exhaustive header arithmetic is not an exhaustive execution of either candidate. Trusted native execution is required. Qualification never installs packages or contacts a service.

Hand-authored SVG files are their own editable sources. They use DejaVu Sans with a sans-serif fallback, no bundled fonts and no remote assets. No Typst compilation is needed or claimed. Rendering tool and font observations belong in the external evidence directory.

The expanded teaching uses original explanations, worked traces and code-assisted hints. [Python Crash Course's fundamentals-to-projects approach](https://nostarch.com/python-crash-course-3rd-edition) and [Software Carpentry's prediction-and-feedback structure](https://swcarpentry.github.io/git-novice/01-basics.html) inform the pedagogy, not copied text or an author's voice. Complete implementations remain separate from public lesson pages.
