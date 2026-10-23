# s05 — Detect corrupted objects

Budget: about 40 minutes; splitting over evenings is expected.

Strengthen `cat-file -p`. Before emitting any payload, require exactly one complete zlib stream with no trailing bytes; a header matching `blob (0|[1-9][0-9]*)`; a decimal length equal to the payload byte count; and a SHA-1 digest of the complete decompressed representation equal to the requested identifier. Return exit 1, nonempty stderr and empty stdout on any violation. Validate before writing stdout. This is a deliberately stricter corruption-checking contract for this training tool; it is not a promise to duplicate every error behaviour of Git. Exercise fixtures are bounded local inputs; production decompression limits and hostile filesystem handling are out of scope.

Completion: pass this stage and every predecessor, add one edge case, and explain the invariant. All later stages preserve earlier valid behaviour.
