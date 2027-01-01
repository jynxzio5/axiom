# Axiom

A general-purpose language for AI agents to write: the fewest total tokens to working code, meaning the fewest mistakes and retries. Axiom has its own compiler and produces native programs through LLVM. This is the alpha.

```text
axiom check main.ax     finds every mistake, with the exact fix; --json for tools
axiom build main.ax     writes build/main.exe next to the program
axiom run main.ax a b   builds and runs it with the arguments a and b
axiom source std.json   shows a module of the standard library
```

| Read this | For |
|---|---|
| [The language](spec/SPEC.md) | every rule, and examples |
| [The standard library](library/STD.md) | all functions and methods |
| [User interfaces](library/UI.md) | windows with buttons, inputs and lists |
| [The network](library/NET.md) | web requests, web servers, JSON and plain connections |
| [VS Code](../editors/vscode/README.md) | the extension for VS Code and Cursor |
| [Folder layout](architecture/LAYOUT.md) | where everything belongs |
| [The compiler](architecture/COMPILER.md) | how a program becomes native code |
| [Roadmap](roadmap/ROADMAP.md) | what comes next |
| `examples/` | small complete programs |

## Building the compiler

Needed on Windows x64: Rust, Visual Studio's C++ tools with the Windows SDK (for linking), and the official LLVM 23 package. The compiler looks for LLVM in `AXIOM_LLVM`, then in `%LOCALAPPDATA%\Programs\LLVM`, then in `C:\Program Files\LLVM`.

```text
cd compiler
cargo build --release      axiom.exe and axiom_runtime.lib in target/release; they belong together
cargo test                 every test
target/release/axiom_benchmark      compares the speed with Rust
```

`AXIOM_ACCEPT=1 cargo test` writes the current compiler messages into the `.err` files of `tests/`; read the difference before keeping it. `AXIOM_ROUNDS=2000 cargo test` tries more randomly damaged programs.

## Limits of the alpha

Windows x64 only. What the library can't do yet is at the end of each of its documents.
