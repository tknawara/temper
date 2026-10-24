# s04 solution walkthrough — deliberately revealed

This private walkthrough accompanies the complete stage-specific Python and Rust solutions. It covers this stage and earlier requirements, not later-stage features. Revealing it records assistance and does not overwrite your workspace.

## Read the lock boundary before the arithmetic

The reference creates one shared store and independent connection workers. A worker may wait for network input indefinitely without owning the store lock. Once its frame is complete, it briefly locks shared state, executes one command, captures a reply, and releases the lock before sending. This ordering is the main correctness argument.

## Python walkthrough

main creates the dictionary and threading.Lock once, then starts a thread for each accepted socket. All workers receive the same dictionary and lock. handle calls reader.frame outside the lock and client.sendall after the with block:

```python
with lock:
    reply = execute(args, store)
client.sendall(reply)
```

execute therefore sees a stable state for its complete operation. increment rejects noncanonical syntax before int conversion, then checks that the current number is at least the signed minimum and strictly less than the signed maximum. The strict upper comparison is deliberate: maximum itself is a valid stored integer but cannot be incremented. Returning None indicates failure; execute returns the exact integer error without changing the old bytes. On success, str(number).encode("ascii") stores the canonical representation.

Do not rely on the interpreter's global lock. It does not express the required atomicity of the entire read–validate–compute–replace sequence. Do not move sendall into the state lock just because it follows execute in the code: a slow reader would then block unrelated clients.

## Rust walkthrough

Arc shares ownership of one Mutex<Store> among workers. Arc::clone creates another owner of the same protected map, not a copy of its entries. Each spawned closure owns a stream and an Arc handle. In serve, the lexical block around state.lock and execute ends before reply.write, dropping the guard and releasing the lock.

```rust
let reply = {
    let mut guard = state.lock()
        .map_err(|_| std::io::Error::other("state lock poisoned"))?;
    execute(args, &mut guard)
};
reply.write(&mut stream)?;
```

This fragment assumes the reference's types and an io::Result context. The reply owns the data needed for transmission, so releasing the guard cannot invalidate it. integer checks canonical ASCII syntax before parsing into i64; checked_add(1) handles overflow without wrapping. Only a valid result reaches the store insertion.

## Reason about every interleaving

Without a lock, A and B may both read 41 and both store 42. With this boundary, whichever worker acquires the lock first stores 42 before the other can read. The second must therefore store 43. Replies can reach the clients in either order, because sending occurs after unlocking; that does not weaken atomic state updates.

## Compare and retry

An idle-client failure points toward accepting/reading serially or holding the lock around a read. Duplicate increment results point toward a lock that starts too late. A changed value after an overflow error points toward committing before validation. Use those distinctions to compare one boundary, not to copy an entire thread implementation. The reference is intentionally a teaching server, not a bounded production worker system.

## Help without losing your work

From your Temper exercise workspace, request the first hint or select a higher level explicitly. --stage selects this chapter. The default is always level 1; --level 2 or --level 3 includes hints up to that level, rather than advancing automatically.

```sh
temper hint --stage s04
temper hint --stage s04 --level 2
temper hint --stage s04 --level 3
```

When you need the complete solution, choose your implementation language:

```sh
temper solution show --stage s04 --profile python
temper solution show --stage s04 --profile rust
```

Revealing a solution records assistance but does not overwrite your files. Full source and its walkthrough are deliberately available through that command, not hidden in this page. Compare one responsibility at a time, close the reference, then implement the idea in your own code. Needing help is not a reason to abandon the experiment.
