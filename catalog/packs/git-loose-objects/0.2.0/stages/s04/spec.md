# s04 — Read stored blob bytes

Budget: about 30 minutes; splitting over evenings is expected.

Add `tinygit cat-file -p <oid>`. Accept exactly 40 lowercase hex characters. Read the loose object in the current repository, decompress zlib data, and write only the payload bytes to stdout, with no added newline. Valid objects in this stage have a valid blob header and matching identity. A missing object or malformed identifier returns exit 1, nonempty stderr and empty stdout. Do not accept paths or abbreviated identifiers. Keep all previous commands working.

Completion: pass this stage and every predecessor, add one edge case, and explain the invariant. All later stages preserve earlier valid behaviour.
