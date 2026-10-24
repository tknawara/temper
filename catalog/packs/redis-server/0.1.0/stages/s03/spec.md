# s03: Share binary-safe key/value state — normative contract

## Runtime

Run the provided executable argv followed by --port PORT, where PORT is decimal 0..65535. Bind only 127.0.0.1; 0 requests an OS-assigned port. After listening, flush exactly LISTENING 127.0.0.1:<actual-port>\n to stdout. No other successful stdout output is allowed; replies go to the client socket. Keep serving until terminated. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Paths to the executable and its parents need not be UTF-8; in Rust skip argv[0] using args_os before decoding options.

## Stage requirements

Add SET key value (exactly three array elements), GET key (two), DEL key [key...] and EXISTS key [key...] (at least two, still at most 16 overall). SET replies +OK\r\n; GET replies with a bulk value or $-1\r\n for absence. DEL returns a RESP integer counting removed keys; duplicates count once. EXISTS returns a RESP integer counting present arguments; duplicates count separately. Empty keys and values are valid; all keys and values are opaque bytes. State outlives connections. At s03 and s04, SET accepts no options. Retain s01–s02 requirements.

## Protocol

Requests are RESP2 arrays of non-null bulk strings. From s02, array count is 1..16 and every bulk length is 0..65536 inclusive. Length fields use canonical unsigned decimal: 0 or a nonzero first digit followed by digits. CRLF means bytes 0d 0a; lengths count bytes, not characters. No inline commands, negative/null lengths, nested arrays or other request types are supported. Commands and options are ASCII case-insensitive; keys and payloads remain opaque bytes. One complete valid frame produces exactly one reply. TCP reads do not define frame boundaries. EOF mid-frame closes that client without a reply. Invalid framing or limits sends -ERR protocol error\r\n then closes that client, not the server. An unknown command sends -ERR unknown command\r\n; wrong arity or options sends -ERR wrong number of arguments\r\n. These command errors leave the connection usable. These limits, exact error spellings and readiness handshake are this pack's contract, not claims about all Redis versions.

## Scope

This is a cumulative educational RESP2 subset, not a production Redis server. No persistence, replication, pub/sub, authentication, TLS or RESP3 is implemented. Readiness, limits and exact errors are pack-specific. Redis is not needed to run the lessons or learner checks.
