# Roadmap

## Design goals

They come from the weak spots of Rust, C++ and C#, and every step below is measured against them.

| Goal | What it avoids | How it is kept |
|---|---|---|
| Memory safety without fights with a borrow checker | Rust: lifetime annotations and rewrites to please the compiler. C++: no safety at all. | Borrows are never stored, so there are no lifetimes to write. Every ownership message names the exact fix. A right program that the compiler rejects counts as a bug of the language. |
| Fast builds | Rust and C++: long waits after every change | `axiom check` shows all mistakes without building. Build times are measured at every step. |
| One small file to ship | C#: a runtime and a garbage collector to carry around | `axiom build` writes one `.exe` that needs nothing but Windows itself. There is no garbage collector, and a feature that a program doesn't use must not make it larger. |

On 1 January 2027, `examples/calculator` with its 160 lines takes 7 ms to check and 109 ms to build, and hello world is one file of 30 KB.

## Steps

<p align="center">
  <img src="../../assets/readme/roadmap.svg" alt="The steps of the table below as layers of a pyramid: eleven are done, Linux is next" width="100%">
</p>

In this order. A step is finished when the spec describes it and its tests pass.

| Step | State |
|---|---|
| **Alpha**: the language, compiler, runtime and a first library | done |
| **Closures** and a **map type** | done |
| **Threads** (`std/thread.ax`) | done |
| **UI library** (`packages/ui/`), see below | done for Windows |
| **Networking** (`packages/net/`, `packages/http/`, `std/json.ax`), see below | done for Windows |
| **Speed pass**, see below | done |
| **VS Code extension** with the logo as the `.ax` file icon (`editors/vscode/`) | done |
| **Self-hosting**: the compiler and the runtime rewritten in Axiom itself, see below | done |
| **Low-level programming**: file formats, drivers, programs without the runtime, see below | done |
| **Tests in the language** (`axiom test`), see below | done |
| **Checking only what changed**, see below | done |
| **Linux**, see below | next |
| **Mac**, see below | later |
| **Licence** for the public repository | last |

## UI library

Goal: the modern look of GPUI and Blood's UI, like a web view but lighter and faster.

- No native Windows controls. The library has its own GPU renderer and draws every control itself: shapes with round corners, shadows and borders, text, pictures.
- It should later run on Mac and Linux from the same code. So only a thin layer knows the system: window, input, fonts and the graphics interface. Layout, controls and the look are the same code everywhere.
- Windows comes first, because the compiler only builds for Windows so far. Mac and Linux need the compiler and the runtime there too. Only `window.ax` has to be written again for them; drawing uses OpenGL 3.3, which all three have.

Besides the controls, a program can paint views itself with `std.canvas` (`packages/canvas/`). It follows the rules of Chromium, so a design for the web can be taken over as it is; most pixels are the same, and the others differ by single steps of brightness.

Not there yet: inputs with several rows, tables that only build the rows in view, writing from right to left, and screen readers.

Where it stands, measured on 1 January 2027 with `examples/tasks` (RTX 5060 Ti, 2560 × 1440):

| | |
|---|---|
| From the start to the visible window | 0.13 s |
| Size of the program | 229 KB, one file (on 2 January, with `std.canvas`) |
| Memory | 68 MB, most of it the graphics driver's |
| Processor while nothing happens | none |
| Check, build | 27 ms, 0.27 s |

## Networking

The web (requests and servers), WebSockets, JSON, plain and encrypted connections, and single packets. Nothing was taken from others: HTTP/1.1, WebSockets and JSON are written in Axiom, and the encryption is the one of the operating system.

Not there yet: servers with `https`, HTTP/2, compressed answers, one connection for several requests, and proxies.

Where it stands, measured on 1 January 2027 on one computer with 12 cores, server and client together. Node.js 24 is there to have something to compare with; it answers on one core:

| | Axiom | Node.js |
|---|---|---|
| Answers per second, one client | 41,000 | 41,000 |
| Answers per second, 50 clients | 210,000 | 64,000 |
| Requests per second, each with a new connection | 11,600 | 7,000 |
| Memory of the server, at first and after the test | 7 MB, 10 MB | 39 MB, 90 MB |
| What has to be shipped | one file of 0.19 MB | Node.js and the script |

The first four rows are from before the speed pass. `examples/notes_server` takes 18 ms to check and 0.25 s to build.

## Speed pass

Goal: maximum speed and the lightest possible output. What was done:

- The runtime no longer contains Rust's standard library or the C library, and has a memory manager of its own. Hello world went from 235 KB to 30 KB.
- Sorting turns what is compared into numbers and sorts those digit by digit.
- Senders and receivers of a channel no longer wait for each other, and a thread that can't get a lock goes to sleep sooner.
- Large programs are split into units that LLVM optimizes at the same time. A program with a window or a server builds in 0.3 s instead of 1.0 to 1.2 s.

`tools/benchmark` measures the programs in `benchmarks/`, each written in Axiom and in Rust. Measured on 1 January 2027 on 12 cores; less than 100 % means faster than Rust:

| Task | Axiom | Rust | Axiom compared with Rust | Before the speed pass |
|---|---|---|---|---|
| Build and throw away trees | 68 ms | 269 ms | 25 % | 100 % |
| Sort texts | 60 ms | 163 ms | 37 % | 155 % |
| Sort 1 million records by a field, twice | 113 ms | 257 ms | 44 % | 137 % |
| Count with a map | 334 ms | 475 ms | 70 % | 100 % |
| Eight threads add 8 million times to one shared number | 517 ms | 685 ms | 76 % | 133 % |
| Sort 2 million numbers | 44 ms | 56 ms | 78 % | 631 % |
| Build and search texts | 129 ms | 152 ms | 85 % | 226 % |
| Prime numbers | 294 ms | 289 ms | 102 % | 103 % |
| Multiply two matrices | 111 ms | 105 ms | 105 % | 95 % |
| Send 5 million messages to another thread | 151 ms | 87 ms | 174 % | 441 % |
| Recursive function calls (Fibonacci of 40) | 367 ms | 205 ms | 179 % | 176 % |
| Size of these programs | 30 to 41 KB | 223 to 296 KB | | 240 KB |
| Time to build one | 50 to 128 ms | 172 to 515 ms | | 85 to 171 ms |

Two tasks are slower than in Rust, and both have a reason:

- Function calls: Axiom stops when a result doesn't fit, a Rust program for release silently goes on with a wrong one. With the same check, Rust needs 372 ms.
- Channels: every message takes the lock of the channel, which is two atomic steps. Rust's channel works without a lock.

What was tried and brought nothing measurable, so it isn't there: LLVM's strongest level (`O3`), and telling LLVM what can't overlap.

## Self-hosting

Goal: the Axiom compiler is written in Axiom and no longer depends on Rust. That is reached: compiler, runtime, tests and tools are written in Axiom. What stays is LLVM with its linker, and a few small helpers from Microsoft's C library, such as `sin` and copying memory, which are linked into programs.

- The first compiler was written in Rust. Each part of the new one had to give exactly the same messages and the same LLVM code before the next one started, for the test programs and for thousands of damaged ones.
- The new runtime was compared with the old one in the same way: millions of random numbers, texts and lists, with the same result to the last byte.
- The compiler builds its own source to exactly the file it is. A test checks that.
- The compiler in Rust is in the history of this repository. Its last version can build the first one in Axiom.

Measured on 1 January 2027, against the compiler in Rust with its runtime:

| | In Axiom | In Rust |
|---|---|---|
| Lines of the compiler, of the runtime | 18,500, 4,400 | 13,000, 2,900 |
| Check the compiler's own source | 66 ms | 205 ms |
| Build it | 1.8 s | 1.9 s |
| Build hello world | 47 ms | 51 ms |
| Size of `examples/calculator`, `tasks`, `notes_server` | 50, 197, 185 KB | 96, 231, 237 KB |

What it brought besides: `std.process`, more of `std.fs`, `std.env` and `std.io`, a clear message where a program is nested too deeply for the compiler, and a small leak of the old runtime that is gone.

## Low-level programming

Goal: Axiom can also write what usually needs C: drivers, loaders, file formats, network protocols.

- `packed extern struct`, `size_of`, `offset_of` and `Array[T, n]` describe memory exactly, without asking for any.
- `Ptr[T]` reads, writes, copies and fills memory, always marked with `unsafe`. `std.bytes` reads and writes numbers in a `List[u8]` without it.
- Numbers wrap around only where that is written, and `static` values let a callback from C tell the program something.
- A struct with `fn free(self)` gives back what C has handed out, whatever way the function ends.
- `axiom build --freestanding` leaves out the runtime and every library that the program doesn't name. A hello world has 2.5 KB, and `--driver` builds a `.sys` file.

What isn't there: inline assembly, bit fields, and other processors than x64.

## Tests in the language

Goal: an agent finds its own mistakes without building test tools first.

- `test "name" { ... }` stands next to the code it tests, and `axiom test` runs all tests of a program or a module.
- A failed `assert` says where it is, what was expected and what came out, for every type.
- Each test is a process of its own, and they run on all processor cores: 19 tests take a quarter of a second, with building them.
- The finished program is the same, byte for byte, with and without tests.

## Checking only what changed

Goal: a small change in a large program is checked at once, and the messages are exactly the same as from a full check.

- Modules without mistakes aren't checked again, as long as they and everything they use stay the same.
- LLVM only works on the parts of a program that changed. If nothing did, a build does nothing.
- Tests whose result can't have changed are not run again.
- A build after any number of changes gives the same file, byte for byte, as a fresh one. That was tried with random changes: the messages of 3,700 checks and 89 finished programs were all the same.

Measured on 2 January 2027, on a Core i5-12400F, with the command started anew each time:

| | Everything anew | One statement changed | Nothing changed |
|---|---|---|---|
| `axiom check`, the 23,700 lines of the compiler | 90 ms | 44 ms | 43 ms |
| `axiom build`, the same | 2.2 s | 0.43 s | 12 ms |
| `axiom build`, a painted app of 820 lines and its library | 0.6 s | 0.15 to 0.3 s | 9 ms |

What is left of a check is reading and parsing all files, and what they declare. A change in a file that most others use, such as the one with all types, still takes nearly as long as everything.

[How it works](../architecture/COMPILER.md#only-what-changed).

## Linux and Mac

Goal: the same program builds and runs on other systems without a change.

- Linux comes first, Mac later.
- The compiler has to write programs for the system, and the runtime, the standard library, the network and the window of the UI library each need the part that calls it.
- All tests have to pass there too.
