# Compute a Git blob identifier

## A label made from the contents

Last lesson made a record cabinet. Now we need a way to name what goes inside. A filename such as `soup.txt` tells us where somebody put a recipe, but not which recipe it contains. Rename the file and its name changes even if the recipe does not. Edit the recipe and its name may stay the same. Git needs an identity that follows the contents instead.

A **blob** is Git's object type for a sequence of file-content bytes. It does not contain the filename, modification time, or permission bits. Those facts belong elsewhere in Git's model. Here we build only blobs. Two files with different names but identical content produce the same blob identifier. This is called **content addressing**: data determines the address used to find it. Our cabinet metaphor now has a twist: the label is calculated from what is in the envelope, not chosen by a person.

We will calculate a label without storing anything. That separation matters. You can ask “what would this object's name be?” even when there is no repository nearby.

## Bytes are not the same thing as visible characters

A byte has 256 possible values, from 0 through 255. A character is a writing symbol. An **encoding** specifies how characters become bytes. ASCII represents a small set of characters, including English letters and decimal digits, with one byte each. UTF-8 represents more characters using variable numbers of bytes: `hello` takes five bytes, while `é` takes two, `c3 a9` in hexadecimal notation. A blob may also be an image or contain arbitrary bytes that are not valid UTF-8. Do not decode it just to count it.

**Hexadecimal**, or hex, writes numbers using sixteen digits: `0` through `9`, then `a` through `f` for ten through fifteen. Two hex digits represent one byte: `00` is zero, `0a` is ten, `20` is thirty-two, and `ff` is 255. Spaces in a hex dump help us see byte boundaries; those spaces are not necessarily bytes in the data. ASCII's `h` is byte `68` in hex. The text characters `6` and `8` would be two different bytes, so a hex display is not a replacement for the original data.

A **NUL** byte has value zero, displayed as `00` in hex or `\0` in a programming string. A **line feed** (LF) is byte `0a`, often written `\n`. NUL and LF are different values, and neither is the end of a byte array. We will use one NUL to separate metadata from content; any further NUL bytes may simply be part of the content.

## How bytes enter and leave a command

A process normally has three channels: **stdin** (standard input), **stdout** (standard output), and **stderr** (standard error). Stdin supplies data, stdout carries the intended result, and stderr carries diagnostics. These are streams of bytes, not inherently lines of text.

In a shell, a pipe `|` connects the stdout of the command on its left to the stdin of the command on its right:

```sh
printf 'hello' | tinygit hash-object --stdin
```

`printf` emits the five bytes of `hello` and no automatic newline. `hash-object` selects the operation. `--stdin` tells TinyGit to take content from stdin rather than a filename argument. There is no `-w` flag yet: this command must not write an object or create `.git`. When the first process finishes, the reader reaches end-of-file, meaning no more input is coming. Reading to end-of-file is not the same as stopping at LF or NUL.

Use the `tinygit` shell launcher from s01, or replace it with the absolute command for your Python source or built Rust executable. The conceptual command name is not installed automatically. To try the example without any repository, run it in a subshell after `scratch=$(mktemp -d)` and `cd "$scratch" || exit 1`, as in s01. Keep all manual storage experiments out of Temper's own `.git`.

## Build the envelope before calculating its label

Git does not hash the payload alone. The exact representation is:

```text
ASCII bytes of "blob " + ASCII decimal payload length + NUL + payload bytes
```

The type says what the object is. The decimal length says how many bytes of payload follow. NUL marks where this textual header ends, so the payload can begin with any byte at all. The length counts the payload only, not the header. Decimal means ordinary base-ten notation: a ten-byte payload uses the characters `10`, not the hex spelling `a`.

For `hello`, work through every byte:

```text
part           readable notation     hexadecimal bytes
kind + space   blob                  62 6c 6f 62 20
length         5                     35
separator      NUL                   00
payload        hello                 68 65 6c 6c 6f
```

The first row includes the space after `blob`. The header has seven bytes: four letters, a space, one length digit, and NUL. Add five payload bytes and the complete hash input is twelve bytes. In Python byte-string notation it is `b"blob 5\0hello"`. Do not feed the quote marks, the leading `b`, or the two printed characters `\0` into the hash.

**SHA-1** is a hash algorithm: it turns an arbitrary-length byte sequence into a fixed-length digest of twenty bytes. It is deterministic: the same input produces the same digest every time. The command displays those twenty bytes as forty lowercase hex characters, two per byte. For our twelve input bytes the result is:

```text
b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0
```

The command prints one LF after that identifier. That output LF is not added to the payload and is not part of the hashed representation. A hash is not encryption: there is no secret key and no “decrypt the digest” operation. It is not compression either: the digest cannot be expanded to recover the recipe. There are more possible inputs than digests, so collisions are possible, and SHA-1 has known collision weaknesses. We use it to match this Git-format subset, not because it is collision-free or a suitable new security design. Modern Git also supports SHA-256 repositories; this pack specifically uses SHA-1 objects.

## Three tiny experiments with surprisingly different answers

These commands only calculate identities and can run in an empty scratch directory:

```sh
printf 'hello' | tinygit hash-object --stdin
printf 'hello\n' | tinygit hash-object --stdin
printf '' | tinygit hash-object --stdin
```

Expected output, in the same order:

```text
b6fc4c620b67d95f953a5c1c1230aaab5db5a1b0
ce013625030ba8dba906f756967f9e9ca394464a
e69de29bb2d1d6434b8b29ae775ad8c2e48c5391
```

The second input has six bytes, so both the header's length digit and the payload change: its representation is `b"blob 6\0hello\n"`. The third has no payload, but it still has a seven-byte representation, `b"blob 0\0"`. Empty input does not mean hashing an empty byte array. Avoid `echo` for these experiments: it normally adds a newline, and its escape handling varies. `printf` lets us state the intended bytes explicitly.

For a visible look at the twelve-byte worked example, this independent Python calculation is useful even if you are implementing Rust:

```sh
python3 -c 'raw = b"blob 5\0hello"; print(len(raw)); print(raw.hex(" "))'
```

`python3 -c` executes the following quoted Python statement. The byte-string literal makes the data explicit, `len` counts bytes, and `.hex(" ")` formats them with a space between bytes. It prints:

```text
12
62 6c 6f 62 20 35 00 68 65 6c 6c 6f
```

This is an inspection tool, not the implementation: it has a fixed example instead of reading stdin. If installed, real Git provides another independent comparison: replace `tinygit` with `git` in the hash-only commands. Without `-w`, Git can calculate these blob identifiers outside a repository too.

## Plan the implementation around byte boundaries

Keep your s01 command dispatch working, then add a branch for `hash-object --stdin`. Read stdin completely into a byte buffer. In Python, use `sys.stdin.buffer`, not the text stream `sys.stdin`. In Rust, use `Read::read_to_end` into a `Vec<u8>`, not `read_to_string`. A text conversion can reject non-UTF-8 input or alter line endings before you ever reach the hash function.

Build a short header from the literal type, the buffer's byte length in decimal, and NUL. Use ASCII for the header's characters, then append or feed the original payload unchanged. Use a maintained SHA-1 library; writing a cryptographic algorithm is not the learning goal. Format its digest as lowercase hex, then print exactly one line containing that identifier. Keep debug output off stdout so a caller can use the result as an address.

The stages should remain separate. This hash-only branch must not call the initializer “just in case,” check for HEAD, or create directories. You do not need the cabinet to calculate the envelope's label.

## Debug the representation, not the random-looking answer

When the identifier is wrong, staring at forty hex characters rarely helps. Inspect the bytes *before* hashing, using stderr during local development so you do not corrupt stdout. For `hello`, compare the twelve-byte hex trace above. If you have only five bytes, you forgot the header. If the separator is `5c 30`, you wrote a backslash and zero rather than NUL. If the end is `0a`, find who added a newline. If your output begins with `b'`, you printed a byte-string representation rather than the identifier text.

A useful edge case is a payload containing both NUL and a byte such as `ff`. Neither should be removed or decoded. Another is `é` encoded as UTF-8: the header must say `blob 2`, not `blob 1`. Empty input catches implementations that skip the header; a no-repository scratch directory catches accidental filesystem work.

## Predict, then explain

**Question:** Someone renames `soup.txt` to `dinner.txt` without editing its content. Someone else leaves the name alone but adds one final LF. Which operation changes this blob identifier?

**Answer:** Renaming alone does not: the filename is absent from the hash input. Adding LF changes the payload and its byte length, so the representation changes and these examples yield a different digest. We should not phrase this as a mathematical promise that every possible edit has a unique hash, because finite digests can collide. For the examples above the different results are explicit calculations.

## Your implementation contract

Add `tinygit hash-object --stdin`. Read stdin as arbitrary bytes. Construct `blob ` + ASCII decimal byte length + one NUL byte + payload. Print the lowercase SHA-1 hexadecimal digest of those constructed bytes followed by one LF. Exit 0. This command works outside a repository and creates no files. Use a maintained SHA-1 library; implementing cryptography is not this exercise. SHA-1 is required for this format subset, not recommended as a new security primitive.

## Work, hints, and a full solution

From the Temper learner workspace, not the scratch directory:

```sh
temper test
temper hint
temper hint --level 2 --stage s02
temper hint --level 3 --stage s02
temper solution show --stage s02 --profile python
temper solution show --stage s02 --profile rust
temper submit
```

`temper hint` always defaults to level 1 for your current stage; it does not advance on repeated calls. `temper hint --level 2 --stage s02` includes hints through level 2, with small Python and Rust snippets. `temper hint --level 3 --stage s02` includes all three hints, adding integration and debugging guidance. `--stage s02` selects this stage. The two `solution show` commands are alternatives: choose your profile to reveal its full implementation and private walkthrough. Without explicit stage or profile options, the solution command uses your workspace's current stage and profile. Viewing a solution records assistance and **does not overwrite your source files**. Compare your byte-construction boundary first, then try again without the reference. `temper test` exercises your implementation; `temper submit` records an attempt when you are ready. Reading this page does not advance your stage.

## Further reading, not required homework

[Pro Git: Git Objects](https://git-scm.com/book/en/v2/Git-Internals-Git-Objects) shows how blobs fit with trees and commits. The complete representation required for this exercise is explained above; the book is optional context.
