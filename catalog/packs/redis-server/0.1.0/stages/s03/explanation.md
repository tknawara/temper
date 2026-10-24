# s03 solution walkthrough — deliberately revealed

This private walkthrough accompanies the complete stage-specific Python and Rust solutions. It covers this stage and earlier requirements, not later-stage features. Revealing it records assistance and does not overwrite your workspace.

## Put ownership before command branches

The central change is a server-owned map, not a new network protocol. All previous framing rules remain in place. Follow a SET through parsing, dispatch, mutation and reply, then follow GET from a different connection. The map must be the same object in both traces even though the readers and sockets are different.

## Python walkthrough

main creates store before entering the accept loop and passes it into handle, which passes it into execute. The dictionary contains only bytes keys and bytes values. Command uppercase conversion applies to args[0], never the remaining arguments. SET checks its exact arity before assigning a new value; GET supplies the lookup result to bulk so None becomes the null response while b"" becomes a zero-length bulk response.

```python
store = {b"k": b""}
value = store.get(b"k")
missing = store.get(b"absent")
# value is empty bytes; missing is None. Do not test `if value`.
```

DEL removes keys one by one and counts successful removals. EXISTS leaves the dictionary unchanged and counts membership for every supplied argument. They therefore intentionally use different loops even though both return integer replies. Validate arity before either loop: an invalid command is not permission to perform a partial update.

## Rust walkthrough

Store is HashMap<Vec<u8>, Vec<u8>>, with the single instance owned outside the sequential connection handling. execute receives a mutable reference to it. A borrowed &[u8] can query an owned Vec<u8> key without allocating a second key; the map still owns the actual stored bytes after the incoming request is dropped.

```rust
let exists = state.contains_key(key); // key: &[u8]
let removed = state.remove(key).is_some();
```

These are separate illustrative operations: the second changes state, the first does not. get returns an Option so empty values cannot be mistaken for absent keys. Reply data must remain valid until written, so pay attention to ownership rather than returning a reference into a temporary request. The stage still serves clients sequentially; mutexes and worker threads are not needed to satisfy s03.

## Work the duplicate trace yourself

Start with k mapped to empty bytes. EXISTS k k missing visits three arguments and gets true, true, false, giving 2. DEL k k visits the same key twice; the first removes the association, the second finds nothing, giving 1. GET k is now null. Writing these map snapshots beside your branches often reveals a counting mistake faster than inspecting reply formatting.

## Compare and retry

If data vanishes only across reconnects, move the map's creation to server scope instead of changing SET. If empty values come back null, replace truthiness with absence handling. If K and k collide, inspect normalization. Once understood, close the reference and implement the ownership change first, then the four commands one at a time. No disk persistence or concurrent worker design is introduced here.

## Help without losing your work

From your Temper exercise workspace, request the first hint or select a higher level explicitly. --stage selects this chapter. The default is always level 1; --level 2 or --level 3 includes hints up to that level, rather than advancing automatically.

```sh
temper hint --stage s03
temper hint --stage s03 --level 2
temper hint --stage s03 --level 3
```

When you need the complete solution, choose your implementation language:

```sh
temper solution show --stage s03 --profile python
temper solution show --stage s03 --profile rust
```

Revealing a solution records assistance but does not overwrite your files. Full source and its walkthrough are deliberately available through that command, not hidden in this page. Compare one responsibility at a time, close the reference, then implement the idea in your own code. Needing help is not a reason to abandon the experiment.
