# Folder layout

The root holds folders only, never files. Every file has exactly one right place, listed here. A new kind of file gets a folder in this list first, then the file.

| Folder | What belongs there |
|---|---|
| `docs/` | Everything written for readers. `README.md` is the start page. |
| `docs/spec/` | `SPEC.md`, the language definition. The compiler follows it, not the other way round. |
| `docs/library/` | `STD.md`, the list of everything in the standard library, and one document for each package. |
| `docs/architecture/` | How the project is built: this layout, the compiler's stages. |
| `docs/roadmap/` | `ROADMAP.md`, what comes next and in which order. |
| `assets/logo/` | The logo in its original form. |
| `compiler/` | The compiler, a Rust workspace with its own `Cargo.toml` and build output (`target/`). |
| `compiler/crates/` | One crate per compiler stage, see below. |
| `runtime/` | The small native library linked into every Axiom program: memory, text, files, threads. In Rust, but without its standard library. |
| `std/` | The standard library, written in Axiom. One file each. |
| `packages/` | The parts of the standard library that need several files, one folder each. `ui/ui.ax` is what programs see as `std.ui`; the files next to it are private. So far: `http/`, `net/` and `ui/`. |
| `examples/` | Example programs, one folder each with a `main.ax`. Each one is built and run by the tests. |
| `benchmarks/` | Programs that measure speed, one folder each: the same task as `main.ax` and as `main.rs`, to compare with Rust. |
| `tools/` | Programs for people who work on Axiom, one folder each. `benchmark/` runs everything in `benchmarks/` and writes a table. |
| `tests/run/` | Programs that must compile and print exactly what the `.out` file next to them says; an `.in` file is what the user types. A program of several files is a folder with a `main.ax`, and its C libraries are in `lib/`. |
| `tests/errors/` | Programs that must be rejected with exactly the messages in the `.err` file next to them. |
| `tests/stops/` | Programs with bugs that must stop with exactly the messages in the `.err` file next to them. |

Planned, created when the work starts:

| Folder | What it is for |
|---|---|
| `editors/vscode/` | The VS Code extension, with the logo as the `.ax` file icon. |

## Compiler crates

Each crate may only use the ones above it in this list.

| Crate | Job |
|---|---|
| `axiom_diagnostics` | Source files, positions, and errors: place, what is wrong, exact fix; as text or JSON. |
| `axiom_lexer` | Text to tokens. |
| `axiom_ast` | The syntax tree's data types. |
| `axiom_parser` | Tokens to syntax tree. |
| `axiom_check` | Names, types, ownership and borrows; turns the syntax tree into a typed program. |
| `axiom_codegen` | Typed program to LLVM IR, then machine code and the linked `.exe`. |
| `axiom_cli` | The `axiom` command. |

`runtime/` and `tools/` belong to the same Rust workspace. The runtime is linked into the programs, not into the compiler.

## Rules

- File and folder names are lower case with `_`, except `README.md`, `SPEC.md` and `LAYOUT.md`-style documents.
- Unit tests sit in the `tests/` folder of the crate they test; whole-program tests sit in the root `tests/`.
- Build output only ever goes to `compiler/target/`, or next to a program into its own `build/` folder.
- Build output never goes into git. Each folder where it appears has its own `.gitignore`, so the root stays free of files.
- No outside Rust packages without a written reason in this file. So far there are none.
