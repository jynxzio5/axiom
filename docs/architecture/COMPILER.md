# How the compiler works

```text
main.ax → tokens → syntax tree → typed program → LLVM IR → machine code → main.exe
         lexer     parser        check           codegen   LLVM           lld-link + runtime
```

There is no step through another programming language. LLVM runs inside the compiler (`LLVM-C.dll`).

## Messages

Every stage reports a `Diagnostic`: place, what is wrong, exact fix, and the fix as text changes where it is one. After a mistake each stage goes on, so that one run finds every independent mistake:

- The parser skips to the next statement. `habits.rs` knows what programmers write in other languages, reports the Axiom form and goes on as if it had been written.
- An expression with a mistake gets a type that fits everywhere, so nothing complains about it again.
- A change that solves several mistakes is shown once.

If a message is unclear or not exact, that counts as a bug. `tests/errors/` holds every message word for word.

## Check

`axiom_check` loads the modules, declares all types and signatures, then checks each function: types and names first (`expressions.rs`, `calls.rs`, `matches.rs`), then the flow of ownership (`ownership.rs`), which follows moves and borrows through branches and loops. The result is a typed program in which every move, borrow and copy is already decided.

## Code generation

| Axiom | Machine |
|---|---|
| numbers, `bool`, `Ptr` | registers |
| everything else | passed by address; large results are written to a place the caller gives |
| `str`, `List[T]` | address, length, capacity; capacity 0 means borrowed or constant, so never freed |
| a borrow | the address or the flat parts of the value; it is never freed |
| `enum` | a number for the case, then its data |
| `Option` of a pointer or C function | a pointer that may be null |
| `fn(...)` | address of the code and address of the closure's environment, which is null for a function with a name |
| `Map[K, V]` | a struct of the standard library: a list of entries and a list of slots that find them by hash |
| `Id[T]` | slot and generation, so an outdated `Id` is noticed |
| generics | one copy of the function for each set of types |

Each block frees its values at its end. A variable that is moved on only some paths has a hidden flag. Overflow, indexes, slices, division and conversions are checked, and the message names the line in the user's program, also when the check is inside the standard library.

### Closures

The body of a closure is checked like a function of its own, in which every variable around it is a borrowed local; those it really uses become its captures. Code that is called through a value gets the environment as a hidden last parameter. The environment starts with a table of two functions that free and copy it, then the captured values follow. A plain closure has flat copies of them on the stack, which nobody frees; `own fn` has them on the heap and owns them. For the ownership check a plain closure is a borrow of everything it reads, and it ends with the function that created it.

### Maps

`Map` is written in Axiom (`std/prelude.ax`). The compiler adds what a library can't do (`maps.rs`): the hash of a key, the place behind `map[key]`, loops over the entries, and `==`. Hashes start with a random number in every run, so nobody can prepare keys that make a program slow; the order of the entries doesn't depend on it. In generic code two functions count as equal when they are the same one.

## Runtime

`runtime/` is linked into every program: memory, texts, lists, pools, files, output and the message of a bug. With `AXIOM_CHECK_MEMORY=1` a program checks its own memory: exit code 102 means something was never freed, 103 freed twice, 104 used after it was freed. The tests run every program this way.

## Tests

| Where | What |
|---|---|
| `compiler/crates/*/tests/` | each stage alone; for the parser also that applying a fix gives the right program |
| `tests/errors/` | wrong programs and their exact messages |
| `tests/run/` | programs, their output, and that they free all memory |
| `tests/stops/` | bugs, and that the message names the right line |
| `axiom_codegen/tests/damaged.rs` | randomly damaged programs: the compiler must answer with a message, never crash |
| `axiom_cli/tests/damaged_runs.rs` | damaged programs the compiler accepts: they must run without memory errors |
