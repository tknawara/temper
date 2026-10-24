# Read stored blob bytes

## Open the parcel, not the contents

So far, TinyGit can put a blob into its object store. Now imagine saving a tiny drawing, closing the program, and asking for that drawing tomorrow. Computing an identifier is not enough: the store must give back the exact bytes. A reader that quietly replaces an unfamiliar character or adds a friendly newline has changed the drawing.

Think of the loose object as a parcel. Its filename is the retrieval label, zlib is the outer wrapping, and the Git header is a note describing the contents. Your task is to remove the wrapping and note, then return the contents untouched. The metaphor stops there: compression is not protection against a malicious sender, and a filename is not proof that the contents are correct. Stage 05 will check those claims independently.

`tinygit cat-file -p <oid>` is the new command. Replace `<oid>` with the complete object identifier, without angle brackets. In Git, `-p` requests a readable presentation of an object; for the blobs supported here, that means the original payload itself. A blob is a sequence of bytes, not necessarily a text document.

## An identifier is not a path

An object identifier in this exercise has exactly 40 characters, all from `0123456789abcdef`. Hexadecimal writes each byte using two characters. The identifier is the lowercase hexadecimal rendering of the 20-byte SHA-1 digest introduced earlier. Forty characters is a format rule, not permission to accept any forty-character string.

Check that rule before slicing the string or joining path components. Only then use its first two characters as the directory and its remaining 38 as the filename under `.git/objects`. For example, an identifier beginning `ab` belongs under `.git/objects/ab/`; you still need all the remaining characters to choose the file. Do not search for a matching abbreviation.

Why this order? A path-like argument such as `../notes` is a request to navigate the filesystem, not an object address. A strict alphabet rejects slashes, dots, whitespace, and uppercase letters together. In Rust there is another benefit: validating ASCII bytes before string slicing establishes that offsets two and forty are character boundaries. Arbitrary Unicode strings do not have that property.

This is a useful boundary, not a complete filesystem security system. It prevents the identifier itself from being a path; it does not solve hostile symlinks or concurrent changes to the repository. Those concerns are outside this exercise. A syntactically valid identifier can also name an object that does not exist. Report that as an error, not as an empty blob: absence and an existing zero-byte payload are different facts.

## Undo the wrapping in the right order

Read the stored file as bytes. It contains a zlib stream, not the raw payload and not a ZIP archive. Decompression produces the complete Git representation: a header, one separator byte, and the payload. Hashing in previous stages used this uncompressed representation; the read operation now takes it apart.

For the five-byte payload `hello`, the representation is written as `blob 5\0hello`. Here `\0` is explanatory notation for one zero-valued byte, called NUL. It is not a backslash followed by the digit zero. `blob 5` occupies six bytes; the separator occupies one; the payload occupies five.

```
header:     62 6c 6f 62 20 35
separator:  00
payload:    68 65 6c 6c 6f
```

Find the first NUL in the decompressed bytes. Everything before it is the header; everything after it is the payload. Do not split the payload into fields, trim it, or decode it as text. This is the point where a byte-oriented interface saves you work: you do not need to understand a picture to return a picture.

Consider the representation `blob 4\0A\0B\n`. The payload bytes are `41 00 42 0a`: A, NUL, B, newline. There are two NUL bytes in the representation, but only the first is structural. Splitting on every NUL would break the payload apart. Removing the final newline would be just as wrong as adding one.

A focused parser fragment in Python is:

```python
header, separator, payload = raw.partition(b"\0")
```

`partition` stops at the first occurrence. If it found none, `separator` is empty; treat that as a malformed representation rather than pretending the whole buffer is content. In Rust, the corresponding operation is finding a position, then borrowing the bytes after it:

```rust
let delimiter = raw.iter().position(|&byte| byte == 0);
```

The result is an `Option`: `None` means there is no separator. Handle that case before taking a slice. These fragments identify the boundary; they are not a complete reader or the corruption checks from the next stage.

## Stdout is a delivery channel

Standard output, or stdout, is the stream a shell can display, redirect into a file, or pipe to another program. Standard error, or stderr, is a separate stream for explanations when something goes wrong. Returning a blob through stdout makes the reader useful without teaching it about every file format.

Keep stdout strictly for the payload. Python's `print(payload)` prints a representation such as `b'hello'` and normally adds a newline. Decoding the payload first can fail on non-text bytes or transform them if replacement decoding is used. Instead, the relevant API is `sys.stdout.buffer.write(payload)`. In Rust, import `std::io::Write` and use `write_all` on stdout rather than `println!`. `write_all` handles a writer accepting only part of a slice at a time.

For `hello`, success emits exactly five bytes. There is no sixth `0a` byte. When you display this directly in a terminal, your next shell prompt may appear immediately after `hello`; that awkward appearance is evidence of fidelity, not something to fix. For an empty blob, success emits zero bytes and exits successfully. For a missing object, emit zero stdout bytes too, but exit 1 and explain the failure on stderr.

## A safe byte experiment

Use a disposable repository, never Temper's managed workspace or a repository holding your work. The following standalone Python experiment creates its own temporary directory and removes only that directory when it finishes. It uses system Git as a reference and does not modify your implementation. Run it where Python 3 and Git are available.

```sh
python3 - <<'PY'
import pathlib, subprocess, tempfile, zlib
with tempfile.TemporaryDirectory() as directory:
    root = pathlib.Path(directory)
    subprocess.run(["git", "init", "--quiet", directory], check=True)
    payload = b"A\0B\n"
    oid = subprocess.check_output(
        ["git", "hash-object", "-w", "--stdin"], cwd=root,
        input=payload).decode("ascii").strip()
    stored = root / ".git" / "objects" / oid[:2] / oid[2:]
    raw = zlib.decompress(stored.read_bytes())
    returned = subprocess.check_output(["git", "cat-file", "-p", oid], cwd=root)
    print("representation:", raw.hex(" "))
    print("returned:", returned.hex(" "))
PY
```

The shell's `<<'PY'` notation feeds the following lines to Python as its program; the final `PY` closes that input. `--quiet` reduces initialization chatter, `-w` stores the object, and `--stdin` supplies its payload through standard input. `cwd=root` makes each object command operate in the temporary repository. Capturing the output as bytes avoids terminal interpretation. Only the printed identifier is decoded as ASCII; the blob never is.

Predict before running: the representation begins `62 6c 6f 62 20 34 00`, which spells `blob 4` and the separator. The returned bytes are `41 00 42 0a`. Change the payload to `b""`: the representation now has header `blob 0` and a separator, while the returned hex string is empty. Change it to `b"\xff\0"`: retrieval still works even though `ff` is not a valid standalone UTF-8 character. The hexadecimal display is an inspection aid, not what `cat-file` should output.

## Assemble the reader

Keep the command dispatcher small: recognize `cat-file -p` plus one identifier, then hand that identifier to your reader. Validate its spelling, construct the fanout path, read compressed bytes, decompress, find the first separator, and finally write the payload. Preserve the existing init and hash commands. Send filesystem and parsing failures through your existing error path so diagnostics cannot become payload bytes.

At this stage, the successful object fixtures have valid blob headers and matching identities. Do not confuse that teaching assumption with a guarantee about arbitrary disk contents. Missing files and malformed identifiers must already fail cleanly; the next chapter strengthens the reader against corrupt representations. If your experiment yields the header on stdout, you removed only the compression layer. If it yields quotes or `b'...'`, you printed a representation. If it loses a newline, look for `strip`, `trim`, or line-based input/output.

## Predict, then explain

Suppose the payload begins with NUL. Should the reader skip two NUL bytes? No: in `blob 2\0\0X`, the first NUL ends the header and the second is the first payload byte. Return `00 58`. The first delimiter is a boundary; its value does not become forbidden inside the data.

Would changing the original file's name change the returned blob? No. A blob stores content without its filename. Full Git uses tree objects to connect names, modes, and object identifiers, and commit objects to connect trees to history and metadata. Those structures, branches with commits, packfiles, and checkout are not implemented here. You have built one useful component of Git, not a complete version-control system.

## Help that meets you where you are

From your Temper learner workspace, `temper hint` shows level 1 every time; it does not advance automatically. Request level 2 or 3 explicitly to receive all hints up to that level:

```sh
temper hint
temper hint --level 2 --stage s04
temper hint --level 3 --stage s04
temper solution show --stage s04 --profile python
temper solution show --stage s04 --profile rust
```

The two solution commands are alternatives for the two language profiles. Revealing a full solution records assistance but does not overwrite your files. The complete implementation stays in the CLI solution view, not in this page. Try the first hint, make one small change, and compare your byte-handling choices with the private walkthrough only if you need it. After studying a solution, close it and rebuild the reader from your own explanation of the data flow.

## Your implementation contract

Add `tinygit cat-file -p <oid>`. Accept exactly 40 lowercase hex characters. Read the loose object in the current repository, decompress zlib data, and write only the payload bytes to stdout, with no added newline. Valid objects in this stage have a valid blob header and matching identity. A missing object or malformed identifier returns exit 1, nonempty stderr and empty stdout. Do not accept paths or abbreviated identifiers. Keep all previous commands working.

## Work, test, then submit

```sh
temper test
temper submit
```

Run these commands from your Temper learner workspace. Reading ahead does not advance your recorded stage. Before submitting, explain why a zero-byte successful result and a zero-byte failed result are distinguishable.
