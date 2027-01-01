# Roadmap

## Design goals

They come from the weak spots of Rust, C++ and C#, and every step below is measured against them.

| Goal | What it avoids | How it is kept |
|---|---|---|
| Memory safety without fights with a borrow checker | Rust: lifetime annotations and rewrites to please the compiler. C++: no safety at all. | Borrows are never stored, so there are no lifetimes to write. Every ownership message names the exact fix. A right program that the compiler rejects counts as a bug of the language. |
| Fast builds | Rust and C++: long waits after every change | `axiom check` shows all mistakes without building. Build times are measured at every step. |
| One small file to ship | C#: a runtime and a garbage collector to carry around | `axiom build` writes one `.exe` that needs nothing but Windows itself. There is no garbage collector, and a feature that a program doesn't use must not make it larger. |

On 1 January 2027, `examples/calculator` with its 160 lines takes 7 ms to check and 112 ms to build, and hello world is one file of 30 KB.

## Steps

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
| **Self-hosting**: the compiler rewritten in Axiom itself, see below | in progress |
| **Licence** for the public repository | last |

## UI library

Goal: the modern look of GPUI and Blood's UI, like a web view but lighter and faster.

- No native Windows controls. The library has its own GPU renderer and draws every control itself: shapes with round corners, shadows and borders, text, pictures.
- It should later run on Mac and Linux from the same code. So only a thin layer knows the system: window, input, fonts and the graphics interface. Layout, controls and the look are the same code everywhere.
- Windows comes first, because the compiler only builds for Windows so far. Mac and Linux need the compiler and the runtime there too. Only `window.ax` has to be written again for them; drawing uses OpenGL 3.3, which all three have.

Not there yet: pictures, inputs with several rows, tables that only build the rows in view, writing from right to left, and screen readers.

Where it stands, measured on 1 January 2027 with `examples/tasks` (RTX 5060 Ti, 2560 × 1440):

| | |
|---|---|
| From the start to the visible window | 0.13 s |
| Size of the program | 229 KB, one file |
| Memory | 68 MB, most of it the graphics driver's |
| Processor while nothing happens | none |
| Check, build | 27 ms, 0.27 s |

## Networking

The web (requests and servers), JSON, plain and encrypted connections, and single packets. Nothing was taken from others: HTTP/1.1 and JSON are written in Axiom, and the encryption is the one of the operating system.

Not there yet: servers with `https`, WebSockets, HTTP/2, compressed answers, one connection for several requests, and proxies.

Where it stands, measured on 1 January 2027 on one computer with 12 cores, server and client together. Node.js 24 is there to have something to compare with; it answers on one core:

| | Axiom | Node.js |
|---|---|---|
| Answers per second, one client | 41,000 | 41,000 |
| Answers per second, 50 clients | 210,000 | 64,000 |
| Requests per second, each with a new connection | 11,600 | 7,000 |
| Memory of the server, at first and after the test | 7 MB, 10 MB | 39 MB, 90 MB |
| What has to be shipped | one file of 0.24 MB | Node.js and the script |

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
| Build and throw away trees | 73 ms | 267 ms | 27 % | 100 % |
| Sort 1 million records by a field, twice | 113 ms | 256 ms | 44 % | 137 % |
| Sort texts | 67 ms | 160 ms | 42 % | 155 % |
| Count with a map | 339 ms | 481 ms | 71 % | 100 % |
| Eight threads add 8 million times to one shared number | 556 ms | 669 ms | 83 % | 133 % |
| Sort 2 million numbers | 47 ms | 55 ms | 87 % | 631 % |
| Build and search texts | 138 ms | 153 ms | 91 % | 226 % |
| Multiply two matrices | 107 ms | 104 ms | 102 % | 95 % |
| Prime numbers | 292 ms | 286 ms | 102 % | 103 % |
| Send 5 million messages to another thread | 145 ms | 85 ms | 171 % | 441 % |
| Recursive function calls (Fibonacci of 40) | 357 ms | 202 ms | 177 % | 176 % |
| Size of these programs | 30 to 57 KB | 223 to 296 KB | | 240 KB |
| Time to build one | 55 to 126 ms | 168 to 480 ms | | 85 to 171 ms |

Two tasks are slower than in Rust, and both have a reason:

- Function calls: Axiom stops when a result doesn't fit, a Rust program for release silently goes on with a wrong one. With the same check, Rust needs 372 ms.
- Channels: every message takes the lock of the channel, which is two atomic steps. Rust's channel works without a lock.

What was tried and brought nothing measurable, so it isn't there: LLVM's strongest level (`O3`), and telling LLVM what can't overlap.

## Self-hosting

Goal: the Axiom compiler is written in Axiom and no longer depends on Rust.

- It started once the language was mature enough to write a program of that size in it.
- It is built in `compiler/source/`, part by part. Each part has to give exactly the same messages and the same LLVM code as the Rust compiler before the next one starts. Reading source text is finished; the checker is being written.
- The runtime (`runtime/`) is written in Rust too, so it has to move as well. LLVM stays.
- The Rust compiler builds the first Axiom version of the compiler, which then builds itself. Rust is dropped when the new one passes every test in `tests/` and building itself again gives the same program.
