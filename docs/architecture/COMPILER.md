# How the compiler works

```text
main.ax → tokens → syntax tree → typed program → LLVM IR → machine code → main.exe
         lexer     parser        check           codegen   LLVM           lld-link + runtime
```

There is no step through another programming language. LLVM runs inside the compiler (`LLVM-C.dll`).

The compiler is written in Axiom (`compiler/source/`) and builds itself. `tools/release` lets the finished compiler build its own source again: the result has to be the same file, byte for byte. That works because nothing from the computer or the clock gets into a program.

## Messages

Every stage reports a `Message` (`diagnostics/report.ax`): place, what is wrong, exact fix, and the fix as text changes where it is one. After a mistake each stage goes on, so that one run finds every independent mistake:

- The parser skips to the next statement. `syntax/habits.ax` knows what programmers write in other languages, reports the Axiom form and goes on as if it had been written.
- An expression with a mistake gets a type that fits everywhere, so nothing complains about it again.
- A change that solves several mistakes is shown once.
- A module that isn't found gets one message at its `use`, and none where its name is used.

If a message is unclear or not exact, that counts as a bug. `tests/errors/` holds every message word for word.

Every stage goes as deep as the program is nested. So the parser stops at 200 levels with a message, long before any of them would run out of stack.

## Check

`check/` loads the modules, declares all types and signatures, then checks each function: types and names first (`expressions.ax`, `calls.ax`, `matches.ax`), then the flow of ownership (`ownership.ax`), which follows moves and borrows through branches and loops, for each field on its own. The result is a typed program in which every move, borrow and copy is already decided.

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
| `Array[T, n]` | its items one after the other, where the variable or the field is |
| `packed extern struct` | its fields without gaps, each read and written byte by byte where its address doesn't fit |
| `static` | a global variable that only atomic instructions touch |
| `embed("file")` | a constant `List[u8]` with capacity 0; the same file is in the program once |
| generics | one copy of the function for each set of types |

Each block frees its values at its end. A variable that is moved on only some paths has a hidden flag. Overflow, indexes, slices, division and conversions are checked, and the message names the line in the user's program, also when the check is inside the standard library.

### Closures

The body of a closure is checked like a function of its own, in which every variable around it is a borrowed local; those it really uses become its captures. Code that is called through a value gets the environment as a hidden last parameter. The environment starts with a table of two functions that free and copy it, then the captured values follow. A plain closure has flat copies of them on the stack, which nobody frees; `own fn` has them on the heap and owns them. For the ownership check a plain closure is a borrow of everything it reads, and it ends with the function that created it.

### Maps

`Map` is written in Axiom (`std/prelude.ax`). The compiler adds what a library can't do (`codegen/maps.ax`): the hash of a key, the place behind `map[key]`, loops over the entries, and `==`. Hashes start with a random number in every run, so nobody can prepare keys that make a program slow; the order of the entries doesn't depend on it. In generic code two functions count as equal when they are the same one.

### Threads

`std/thread.ax` is written in Axiom on top of one built-in type that only the library can name: `Cell[T]`, the address of memory with a counter and a lock in front of the content. Copying a cell counts one more owner, and the last one frees the content. `Shared`, `Channel` and `Thread` are structs with a cell in them.

Nothing else is needed to keep threads apart. A closure never changes what it brings along, an `own fn` owns it, and the only global variables are statics, whose every step is atomic. So a new thread either owns its data (`start`) or only reads data that stays where it is until the call ends (`map`).

A lock that is free is taken with one atomic step. A channel has two, one for those who send and one for those who receive: a receiver fetches everything that has arrived at once. Everything that has to wait goes through one list in the runtime (`threads.ax`). It counts the threads that still run, and when the last one is about to wait, it stops the program and prints the list. A thread that waits with a limit (`receive_within`) stands in the list too, so that it can be woken, but counts as running: it goes on by itself.

A struct can have a method `free`, which runs before its fields are freed: `Thread` waits there, a socket is closed there. Such a struct is never copied silently, even if it only consists of numbers. Programs can't clone theirs at all (`types.only_one`). Inside of a generic function that only shows when its types are filled in, so the code generator reports it, and `axiom check` also writes the LLVM IR of a program that has such a struct. The library looks after itself: a `Thread` may be cloned, everything else stands in a `Shared`.

What was printed is collected and sent in large pieces when nobody watches. Before a thread waits for anything, it sends what is there, so that the message of a program that stands still is never missing.

### Packages

`std/` and `packages/` lie next to the `axiom` command, or in a folder around it, so a program never has to be told where they are. The files of a package can use each other's private names, and programs only reach the file with the package's own name.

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
| `png.ax` | reads and writes PNG files |

| File in `packages/canvas/` | Job |
|---|---|
| `canvas.ax` | what programs see as `std.canvas` |
| `sheet.ax` | the pixels: filling boxes and areas, putting layers over each other, blurring. Nothing in its two busiest loops can stop the program, so LLVM computes several pixels at once |
| `shape.ax` | paths, pens, and how much of each pixel they cover |
| `subpixel.ax` | letters with a strip of color at their edges, as browsers write them |

What programs paint themselves is one picture under everything else. The processor makes it, the graphics card only shows it. Layers are as large as the window and are used again for the next ones, because new memory of that size costs more than most of what is painted into it.

The window lives on a thread of its own, so that it can be moved and resized while the program works. That thread turns messages from Windows into events for a channel, and only waits for the program when the size changes, so that the picture always fits. The program's thread never waits for the window's thread, otherwise both could wait for each other; it only posts messages.

After an event, `update` changes the program's data and `view` describes the window again. Everything in it has a number made from its place or `key`, and by that number it keeps its focus, scroll position and movement. A picture is only drawn when something has changed.

A program that uses `std.ui` starts without a console. When it stops because of a bug and nobody would see the message, it shows it in a box (`windowed.ax`).

### The network

| File | Job |
|---|---|
| `packages/net/net.ax` | what programs see as `std.net` |
| `packages/net/system.ax` | sockets; with `tls.ax` the only file that knows the operating system |
| `packages/net/tls.ax` | encryption with the system's own TLS (SChannel), so its updates and its list of trusted certificates count |
| `packages/http/http.ax` | what programs see as `std.http`, and the client |
| `packages/http/server.ax` | the server: one thread takes connections, the others talk to them |
| `packages/http/message.ax`, `url.ax` | first lines, headers and bodies; web addresses |
| `packages/http/socket.ax` | WebSockets: the frames, and the key and its proof at the start |
| `std/json.ax` | reading and writing JSON |

Every connection has a thread of its own while it exists, which then waits for the next one. Threads are simple to write for and show exactly where they wait. The limit of 1000 at the same time is far away for most programs.

Closing has to wake whoever waits. For a connection, Windows has to be told to cancel the waiting `recv`. A port has two bells (events), one for "somebody is here" and one for "closed", and its socket is only touched under a lock that is never held while waiting. So no thread can use the number of a socket that was closed.

### Units

LLVM needs nearly all of the time of a build, and works on one piece of a program with one core. So a program of more than 3,000 lines of LLVM IR is split into units of about 1,200 lines (`codegen/units.ax`), which are optimized at the same time. A function stays with the only one that calls it, and small functions are copied into every unit that calls them, because they are worth being built into their callers; the linker keeps a single copy. The split depends on the program only, never on the computer, so the same program always gives the same file.

### Only what changed

No step trusts a date or a list of changes. Each result is kept under a digest (SHA-256) of everything that it depends on, so a wrong one is never found, and a fresh build gives the same file, byte for byte.

| What | Where | Used again when |
|---|---|---|
| The object file of each unit | `build/main.parts/` | its LLVM IR, the options and the compiler are the same |
| The program | `build/main.parts/made` | no source, no embedded file, no option and no part of the compiler is another one; then nothing is done at all |
| Tests that have passed | `build/main.parts/passed` | the digest of all code that the test can reach is the same (`codegen/reached.ax`). A test that reaches C, the input, the clock, files or threads is run each time |
| Modules without mistakes | `%LOCALAPPDATA%\Axiom\checked` | the module, and the modules it uses, directly or through others, are the same (`check/clean.ax`). Their functions are not checked again. Only for programs with more than 150 KB of source; smaller ones are checked faster than files are read |

For this, a small change has to stay small in the LLVM IR. So texts and tables are named by their content, closures by their function, and the places for messages are in a unit of their own; otherwise one more line at the start of a file would change every function below it. A unit ends where the name of a function decides it, not after a fixed number of lines, so a change only moves the ends next to it.

If a kept object file is damaged, linking fails, and everything is built once more. `AXIOM_FRESH=1` turns all of this off. Anybody may delete these folders at any time.

`AXIOM_TIMES=1` shows how long each step of a build takes, `AXIOM_KEEP_IR=1` leaves the LLVM IR in `build/`.

### What Windows shows

`about(...)` is checked in `check/about.ax`. `codegen/resources.ax` writes the icon, the name and the version into a `.res` file, which the linker puts into the program.

### Private programs

With `--private`, the generator writes a code where a place or a message of the compiler, the library or the runtime would stand (`codegen/codes.ax`), and `command/places.ax` writes the map from codes to texts, which `axiom where` reads. Every code depends on the whole source, so a code of another version is not in the map, instead of meaning something else there. The program is linked with a second runtime, `axiom_runtime_private.obj`, whose own messages are codes, too; its map lies next to it. `tests/building/private.ax` looks for names of files, functions and fields in the finished program.

## Runtime

`runtime/` is linked into every program: memory, texts, lists, sorting, pools, files, output, threads and the message of a bug. Code that a program doesn't use isn't part of it. With `AXIOM_CHECK_MEMORY=1` a program checks its own memory: exit code 102 means something was never freed, 103 freed twice, 104 used after it was freed. The tests run every program this way.

It is written in Axiom (`runtime/source/`), but an ordinary program can't do everything that is needed there: reach memory by its address, take a lock in one step, or keep a value for all threads. So `axiom runtime` builds it in a mode of its own:

- `raw.ax` declares functions that the compiler turns into single instructions (`codegen/raw.ax`), such as `raw.get(address)`.
- `raw.kept()` gives one value for the whole program, which is zero at the start. Ordinary programs have nothing like it.
- Numbers wrap around instead of stopping the program, since hashes and memory blocks need that. Indexes are still checked.
- Every function whose name starts with `ax_` can be called by programs; the compiler declares the same functions with the same types (`codegen/builtins.ax`). Everything else gets names that no program can have.
- The result is one object file, `axiom_runtime.obj`, in which every function is a part of its own, so the linker leaves out what a program doesn't use. `axiom runtime --private` writes the one for private programs.

`system.ax` is the only file that calls Windows.

| Part | How it works |
|---|---|
| Start (`program.ax`) | Windows calls the program directly. The C library is only started if the program has C code: `extern "c"`, or a library in its own `lib/` folder. |
| Memory (`memory.ax`) | Every thread has lists of free blocks in 44 sizes, so that it gets and gives back memory without a lock. Full lists are passed to other threads in batches, and so is everything that a thread has left when it ends. Blocks of more than 32 KB come from Windows. The compiler knows the size of everything it frees and passes it on, so blocks need no head. |
| Sorting (`sorting.ax`) | Keys become 64-bit numbers with the same order, texts 8 bytes at a time. From 400 items on they are sorted digit by digit, shorter lists are merged. Equal items keep their order, and floats that are no number come last. |
| Numbers as texts (`floats.ax`) | The shortest text that gives the same number again, found with Schubfach: three candidates, compared with whole numbers only. Reading uses 128 bits, and exact numbers of any length (`big.ax`) where those can't decide. |
| Small and capital letters (`cases.ax`) | Tables from Unicode 17, packed into texts. |
| Locks (`threads.ax`) | See "Threads" above. |

Functions such as `sin` and `pow` come from Microsoft's C library. When a result is infinite or no number, they report it to parts of that library that aren't started; `codegen/without_c.ax` takes their place. It also switches off the versions for processors with FMA, so that a program without C code gives the same last digit on every computer.

### Without it

`axiom build --freestanding` leaves the runtime out. `codegen/freestanding.ax` has what takes its place:

- The functions that report a bug hand it to the program's `axiom_trap`, or run an invalid instruction. They are small enough to be built into their callers.
- `memcpy`, `memset`, `memmove`, `memcmp` and `__chkstk`, which LLVM calls by itself, are in a unit of their own, and only used if the program doesn't give C its own.
- A closure that reads variables is on the stack, as always. The function in its table that copies it only stops the program, because there is no memory for the copy (`codegen/closures.ax`).
- With `--driver`, LLVM gets a processor without SSE, MMX and AVX (`codegen/llvm.ax`), so that even copies of structs only use the registers for whole numbers. It would calculate fractions with the old x87 unit then, whose registers belong to the interrupted program as well. That is why `refuses` reports every `float` that is read.
- The linker gets no size for a driver's stack, because Windows gives it one, and `/tsaware:no /fixed:no`. Only the tables of closures have fixed addresses. A driver without any has no table of relocations, and no option of `lld-link` adds an empty one. The head of the file doesn't say that they were removed, so Windows can still load it anywhere.
- Every other function of the runtime is a mistake in the program. The generator always knows the place in the program that needs what it writes (`Generator.here`), also inside of the library and of generic code, so the message names the user's line. That is why `axiom check --freestanding` writes the LLVM IR, too.

The function where the program starts, and the rules for names that C knows, are in `check/entry.ax`.

## Tests in a program

A `test` is a function without a name that anything could call. It is checked like every other, also by `axiom build`, so a test never goes out of date without a message. But the code generator only writes what `main` needs, and nothing needs a test: the finished program is the same, byte for byte, as without it.

`axiom test` lets `main` out instead and writes a start that runs one test, the one whose number is in the variable `AXIOM_TEST` (`codegen/tests.ax`). `command/testing.ax` starts this program once for each test, on all processor cores. A test that comes to its end gives an exit code of its own, so one that calls `env.exit(0)` halfway hasn't passed.

`assert` is not a call: the code generator keeps both sides of the comparison and, when it is wrong, writes them as they stand in Axiom. This function (`Helper.Tell`) exists for every type, also for those without `Show`. Of a long text, the part where the two sides begin to differ is shown.

A file without `main` is a module. Its tests run as part of a program that only consists of `use` with its name, and `command/homes.ax` finds the folder where the names of modules start, as it does for editors.

## Editors

`axiom inspect main.ax` is the compiler for editors. It runs the ordinary check, so an editor shows the same messages as `axiom check`, and also writes down what every name means (`check/inspection.ax`). The checker notes that at the places where it looks a name up anyway, and only when somebody asked for it. There is no second program that understands Axiom, and nothing stays running: the editor starts the compiler again after a change.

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

`tools/test` runs them all with the command that `tools/release` has built.

| Where | What |
|---|---|
| `tests/errors/` | wrong programs and their exact messages |
| `tests/run/` | programs, their output, and that they free all memory |
| `tests/stops/` | bugs, and that the message names the right line |
| `tests/freestanding/` | programs without the runtime, the head of a driver, and that its machine code has no vectors |
| `tests/testing/` | what `axiom test` says, and that tests leave no trace in a finished program |
| `tests/building/` | icon and version as Windows reads them, that a private program says nothing about its source, and that a build after a change gives the same file as a fresh one, also when what was kept is damaged |
| `tests/memory/` | programs that measure their memory, for what only shows after a long time |
| `building.ax` | runs `tests/building/`, and the tests inside the compiler and the library |
| `programs.ax` | builds and runs the others above, the examples, and a server that answers a program not written in Axiom |
| `messages.ax` | the examples in the documents are right, and no nesting is too deep for the compiler |
| `fixes.ax` | applying the fix to a habit from another language gives the right program |
| `editors.ax` | what fits at a place, modules, unsaved files; every name in every Axiom file of the project has a meaning; editors get the same messages as `axiom check` |
| `damage.ax` | randomly damaged programs: the compiler answers with a message and never crashes, and what it accepts runs without memory errors |
| `itself.ax` | the compiler builds its own source to exactly the file it is, and both runtimes |
| `editors/vscode/tests/` | the files of the extension, and everything it does in a real editor; `tools/test` doesn't run them |
| `benchmarks/` | speed compared with Rust; `tools/benchmark` runs them, the tests don't |
