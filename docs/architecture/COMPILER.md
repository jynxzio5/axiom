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

`axiom_check` loads the modules, declares all types and signatures, then checks each function: types and names first (`expressions.rs`, `calls.rs`, `matches.rs`), then the flow of ownership (`ownership.rs`), which follows moves and borrows through branches and loops, for each field on its own. The result is a typed program in which every move, borrow and copy is already decided.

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
| `Cell[T]` | address of a counter, a lock and the content; only in the standard library |
| `Id[T]` | slot and generation, so an outdated `Id` is noticed |
| generics | one copy of the function for each set of types |

Each block frees its values at its end. A variable that is moved on only some paths has a hidden flag. Overflow, indexes, slices, division and conversions are checked, and the message names the line in the user's program, also when the check is inside the standard library.

### Closures

The body of a closure is checked like a function of its own, in which every variable around it is a borrowed local; those it really uses become its captures. Code that is called through a value gets the environment as a hidden last parameter. The environment starts with a table of two functions that free and copy it, then the captured values follow. A plain closure has flat copies of them on the stack, which nobody frees; `own fn` has them on the heap and owns them. For the ownership check a plain closure is a borrow of everything it reads, and it ends with the function that created it.

### Maps

`Map` is written in Axiom (`std/prelude.ax`). The compiler adds what a library can't do (`maps.rs`): the hash of a key, the place behind `map[key]`, loops over the entries, and `==`. Hashes start with a random number in every run, so nobody can prepare keys that make a program slow; the order of the entries doesn't depend on it. In generic code two functions count as equal when they are the same one.

### Threads

`std/thread.ax` is written in Axiom on top of one built-in type that only the library can name: `Cell[T]`, the address of memory with a counter and a lock in front of the content. Copying a cell counts one more owner, and the last one frees the content. `Shared`, `Channel` and `Thread` are structs with a cell in them.

Nothing else is needed to keep threads apart. A closure never changes what it brings along, an `own fn` owns it, and there are no global variables. So a new thread either owns its data (`start`) or only reads data that stays where it is until the call ends (`map`).

A lock that is free is taken with one atomic step. A channel has two, one for those who send and one for those who receive: a receiver fetches everything that has arrived at once. Everything that has to wait goes through one list in the runtime (`threads.rs`). It counts the threads that still run, and when the last one is about to wait, it stops the program and prints the list.

A struct of the standard library can have a private method `free`, which runs before its fields are freed: `Thread` waits there, a socket is closed there. Such a struct is never copied silently, even if it only consists of numbers, and the library must not clone it; it stands in a `Shared` instead. Programs can't do this, because a copy of such a value would need rules of its own.

What was printed is collected and sent in large pieces when nobody watches. Before a thread waits for anything, it sends what is there, so that the message of a program that stands still is never missing.

### Packages

`std/` and `packages/` are built into the compiler (`library.rs`), so a program never has to be told where they are. The files of a package can use each other's private names, and programs only reach the file with the package's own name.

### User interfaces

| File in `packages/ui/` | Job |
|---|---|
| `ui.ax` | what programs see: views, `run` with its loop, and `test` |
| `item.ax`, `layout.ax` | the flat list of things in a window, and where each one stands |
| `screen.ax`, `edit.ax` | focus, mouse, keyboard, scrolling, and the text in an input |
| `paint.ax`, `theme.ax` | how every control looks, dark and light |
| `text.ax`, `font.ax` | rows of text; letters from TrueType files, drawn by the library itself |
| `gpu.ax` | boxes with round corners, shadows and letters, all drawn by one shader in one call |
| `window.ax` | the only file that knows the operating system |
| `png.ax` | writes the pictures of `test` |

The window lives on a thread of its own, so that it can be moved and resized while the program works. That thread turns messages from Windows into events for a channel, and only waits for the program when the size changes, so that the picture always fits. The program's thread never waits for the window's thread, otherwise both could wait for each other; it only posts messages.

After an event, `update` changes the program's data and `view` describes the window again. Everything in it has a number made from its place or `key`, and by that number it keeps its focus, scroll position and movement. A picture is only drawn when something has changed.

A program that uses `std.ui` starts without a console. When it stops because of a bug and nobody would see the message, it shows it in a box (`windowed.rs`).

### The network

| File | Job |
|---|---|
| `packages/net/net.ax` | what programs see as `std.net` |
| `packages/net/system.ax` | sockets; with `tls.ax` the only file that knows the operating system |
| `packages/net/tls.ax` | encryption with the system's own TLS (SChannel), so its updates and its list of trusted certificates count |
| `packages/http/http.ax` | what programs see as `std.http`, and the client |
| `packages/http/server.ax` | the server: one thread takes connections, the others talk to them |
| `packages/http/message.ax`, `url.ax` | first lines, headers and bodies; web addresses |
| `std/json.ax` | reading and writing JSON |

Every connection has a thread of its own while it exists, which then waits for the next one. Threads are simple to write for and show exactly where they wait. The limit of 1000 at the same time is far away for most programs.

Closing has to wake whoever waits. For a connection, Windows has to be told to cancel the waiting `recv`. A port has two bells (events), one for "somebody is here" and one for "closed", and its socket is only touched under a lock that is never held while waiting. So no thread can use the number of a socket that was closed.

### Units

LLVM needs nearly all of the time of a build, and works on one piece of a program with one core. So a program of more than 3,000 lines of LLVM IR is split into units of about 1,200 lines (`units.rs`), which are optimized at the same time. A function stays with the only one that calls it, and small functions are copied into every unit that calls them, because they are worth being built into their callers; the linker keeps a single copy. The split depends on the program only, never on the computer, so the same program always gives the same file. Nothing is kept from one build for the next.

`AXIOM_TIMES=1` shows how long each step of a build takes, `AXIOM_KEEP_IR=1` leaves the LLVM IR in `build/`.

## Runtime

`runtime/` is linked into every program: memory, texts, lists, sorting, pools, files, output, threads and the message of a bug. Code that a program doesn't use isn't part of it. With `AXIOM_CHECK_MEMORY=1` a program checks its own memory: exit code 102 means something was never freed, 103 freed twice, 104 used after it was freed. The tests run every program this way.

It is written in Rust without Rust's standard library (`no_std`), which alone would be more than 200 KB. `system.rs` is the only file that calls Windows.

| Part | How it works |
|---|---|
| Start (`program.rs`) | Windows calls the program directly. The C library is only started if the program has C code: `extern "c"`, or a library in its own `lib/` folder. |
| Memory (`memory.rs`) | Every thread has lists of free blocks in 44 sizes, so that it gets and gives back memory without a lock. Full lists are passed to other threads in batches. Blocks of more than 32 KB come from Windows. The compiler knows the size of everything it frees and passes it on, so blocks need no head. |
| Sorting (`sorting.rs`) | Keys become 64-bit numbers with the same order, texts 8 bytes at a time. From 400 items on they are sorted digit by digit, shorter lists are merged. Equal items keep their order, and floats that are no number come last. |
| Locks (`threads.rs`) | See "Threads" above. |

Functions such as `sin` and `pow` come from Microsoft's C library. When a result is infinite or no number, they report it to parts of that library that aren't started; `without_c` in `generator.rs` takes their place. It also switches off the versions for processors with FMA, so that a program without C code gives the same last digit on every computer.

## Editors

`axiom inspect main.ax` is the compiler for editors. It runs the ordinary check, so an editor shows the same messages as `axiom check`, and also writes down what every name means (`names.rs`). The checker notes that at the places where it looks a name up anyway, and only when somebody asked for it. There is no second program that understands Axiom, and nothing stays running: the editor starts the compiler again after a change.

On stdin come the files that are open in the editor, because they may not be saved yet: for each a line with its path, a line with its number of bytes, then its text. The answer is one JSON object:

| Field | Content |
|---|---|
| `problems` | the messages, as in `axiom check --json` |
| `declarations` | everything that is named in the program: kind, declaration as text, type, the comment above it, place |
| `files` | for each file its names: line, first and last column, number of the declaration |
| `outline` | what the asked file declares, and the parts of it |

`axiom inspect main.ax 12:5` answers what fits at a place instead. The word there is replaced by a marker, and where the checker meets it, it knows which members, fields, cases, types or names are possible. A line that is half written often isn't a statement yet; then only the value in front of the cursor is checked.

A file without `main` is checked as a module of a program in the topmost folder from which its `use` lines lead to files. Files of the standard library are checked as the library.

## Tests

| Where | What |
|---|---|
| `compiler/crates/*/tests/` | each stage alone; for the parser also that applying a fix gives the right program |
| `tests/errors/` | wrong programs and their exact messages |
| `tests/run/` | programs, their output, and that they free all memory |
| `tests/stops/` | bugs, and that the message names the right line |
| `axiom_check/tests/names.rs` | every name in every Axiom file of the project has a meaning; editors get the same messages as `axiom check`; unfinished programs are no problem |
| `axiom_cli/tests/inspect.rs` | what fits at a place, modules, unsaved files |
| `axiom_codegen/tests/damaged.rs` | randomly damaged programs: the compiler must answer with a message, never crash |
| `axiom_cli/tests/damaged_runs.rs` | damaged programs the compiler accepts: they must run without memory errors |
| `editors/vscode/tests/` | the files of the extension, and everything it does in a real editor; `cargo test` doesn't run them |
| `benchmarks/` | speed compared with Rust; `tools/benchmark` runs them, the tests don't |
