# s05: Expire values with monotonic deadlines — normative contract

## Runtime

Run the provided executable argv followed by --port PORT, where PORT is decimal 0..65535. Bind only 127.0.0.1; 0 requests an OS-assigned port. After listening, flush exactly LISTENING 127.0.0.1:<actual-port>\n to stdout. No other successful stdout output is allowed; replies go to the client socket. Keep serving until terminated. Invalid CLI arguments exit 2 with nonempty stderr and no readiness line. Paths to the executable and its parents need not be UTF-8; in Rust skip argv[0] using args_os before decoding options.

## Stage requirements

Extend SET to SET key value [PX milliseconds], with either three or five array elements. PX is ASCII case-insensitive; duration must be canonical decimal 1..86400000 inclusive. Invalid duration returns -ERR invalid expire time\r\n without changing state. Unknown options or wrong arity use -ERR wrong number of arguments\r\n. SET without PX clears any old TTL; SET with PX resets it. Add PTTL key (two elements): return :-2\r\n for absent/expired, :-1\r\n for persistent, otherwise remaining whole milliseconds rounded down, at least zero. At now >= deadline the entry is absent. GET, DEL, EXISTS and INCR must observe expiry; INCR preserves a live entry's existing TTL. Use a monotonic clock; background expiry is not required. All previous requirements remain in force.

## Protocol

Requests are RESP2 arrays of non-null bulk strings. From s02, array count is 1..16 and every bulk length is 0..65536 inclusive. Length fields use canonical unsigned decimal: 0 or a nonzero first digit followed by digits. CRLF means bytes 0d 0a; lengths count bytes, not characters. No inline commands, negative/null lengths, nested arrays or other request types are supported. Commands and options are ASCII case-insensitive; keys and payloads remain opaque bytes. One complete valid frame produces exactly one reply. TCP reads do not define frame boundaries. EOF mid-frame closes that client without a reply. Invalid framing or limits sends -ERR protocol error\r\n then closes that client, not the server. An unknown command sends -ERR unknown command\r\n; wrong arity or options sends -ERR wrong number of arguments\r\n. These command errors leave the connection usable. These limits, exact error spellings and readiness handshake are this pack's contract, not claims about all Redis versions.

## Scope

This is a cumulative educational RESP2 subset, not a production Redis server. No persistence, replication, pub/sub, authentication, TLS or RESP3 is implemented. Readiness, limits and exact errors are pack-specific. Redis is not needed to run the lessons or learner checks.
