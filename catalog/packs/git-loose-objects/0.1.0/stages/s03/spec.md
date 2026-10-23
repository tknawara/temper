# s03 — Write a compressed loose object

Budget: about 35 minutes; splitting over evenings is expected.

Add `tinygit hash-object -w --stdin`. Require `.git/objects` to exist. Compute the same identifier as s02. Compress the complete header-plus-payload with zlib and write it to `.git/objects/<first two hex characters>/<remaining 38>`. Print the identifier and LF, exit 0. The compressed byte sequence need not match a particular zlib level; decompressed bytes must match. Preserve an existing object at that identifier. Missing repository returns exit 1, nonempty stderr, and empty stdout. No crash durability or concurrent writer guarantee is claimed by this stage.

Completion: pass this stage and every predecessor, add one edge case, and explain the invariant. All later stages preserve earlier valid behaviour.
