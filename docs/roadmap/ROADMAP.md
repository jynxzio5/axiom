# Roadmap

In this order. A step is finished when the spec describes it and its tests pass.

| Step | State |
|---|---|
| **Alpha**: the language, compiler, runtime and a first library | done |
| **Closures** and a **map type** | done |
| **Speed pass**, see below | next |
| **Threads** | later |
| **Networking** (`packages/net/`) | later |
| **UI library** (`packages/ui/`) | later |
| **VS Code extension** with the logo as the `.ax` file icon (`editors/vscode/`) | later |
| **Self-hosting**: the compiler rewritten in Axiom itself, see below | once the language is mature enough |

## Speed pass

Goal: maximum speed and the lightest possible output.

- LLVM's full optimizations: the strongest level, the whole program together with the runtime instead of each on its own, and facts the type checker already knows (what is never changed, what can't overlap).
- Faster sorting. It is the slowest part compared with Rust.
- Smaller programs: leave out everything of the runtime and the C library that a program doesn't use.

Where it stands, measured on 1 January 2027, to compare with afterwards:

| Task | Axiom | Rust |
|---|---|---|
| Recursive function calls (Fibonacci of 40) | 422 ms | 418 ms |
| Prime numbers up to 50 million | 345 ms | 356 ms |
| Multiply two 500 × 500 matrices | 187 ms | 153 ms |
| Build and search 2 million texts | 389 ms | 221 ms |
| Sort 2 million numbers | 394 ms | 109 ms |
| Size of hello world | 232 KB | 128 KB (224 KB with the C runtime built in, as Axiom does) |
| Left on disk by building it | 232 KB, only the program | 2.8 MB |

## Self-hosting

Goal: the Axiom compiler is written in Axiom and no longer depends on Rust.

- It starts once the language is mature enough to write a program of that size in it.
- The runtime (`runtime/`) is written in Rust too, so it has to move as well. LLVM stays.
- The Rust compiler builds the first Axiom version of the compiler, which then builds itself. Rust is dropped when the new one passes every test in `tests/` and building itself again gives the same program.
