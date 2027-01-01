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
| `compiler/` | The compiler, twice until the one in Axiom has replaced the one in Rust. |
| `compiler/source/` | The compiler in Axiom. `axiom.ax` is the command, and every stage has a folder, see below. |
| `compiler/crates/` | The compiler in Rust that builds the other one: a workspace with one crate per stage, its `Cargo.toml` and its build output (`target/`) next to it. |
| `runtime/` | The small native library linked into every Axiom program: memory, text, files, threads. In Rust, but without its standard library. |
| `std/` | The standard library, written in Axiom. One file each. |
| `packages/` | The parts of the standard library that need several files, one folder each. `ui/ui.ax` is what programs see as `std.ui`; the files next to it are private. So far: `http/`, `net/` and `ui/`. |
| `editors/` | Support for editors, one folder each. |
| `editors/vscode/` | The extension for VS Code and editors built on it. `package.json` says what it adds, `source/` is the code, `syntaxes/` the colours, `icons/` the logo in the forms the editor needs, `tests/` its tests, `tools/` the script that packs it. The finished `.vsix` file goes to `build/`. |
| `examples/` | Example programs, one folder each with a `main.ax`. Each one is built and run by the tests. |
| `benchmarks/` | Programs that measure speed, one folder each: the same task as `main.ax` and as `main.rs`, to compare with Rust. |
| `tools/` | Programs for people who work on Axiom, one folder each. `benchmark/` runs everything in `benchmarks/` and writes a table. |
| `tests/run/` | Programs that must compile and print exactly what the `.out` file next to them says; an `.in` file is what the user types. A program of several files is a folder with a `main.ax`, and its C libraries are in `lib/`. |
| `tests/errors/` | Programs that must be rejected with exactly the messages in the `.err` file next to them. |
| `tests/stops/` | Programs with bugs that must stop with exactly the messages in the `.err` file next to them. |

## The compiler in Axiom

Each folder of `compiler/source/` may only use the ones above it in this list.

| Folder | Job |
|---|---|
| `diagnostics/` | Source files, positions, and messages: place, what is wrong, exact fix; as text or JSON. |
| `syntax/` | Text to tokens to syntax tree. |
| `check/` | Names, types, ownership and borrows; turns the syntax tree into a typed program. |
| `codegen/` | Typed program to LLVM IR, then machine code and the linked `.exe`. |
| `command/` | What the `axiom` command does: `build`, and `inspect` for editors. |

## The compiler in Rust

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
- Build output only ever goes to `compiler/target/`, or into a `build/` folder: next to a program, or in the folder of an editor's extension.
- Build output never goes into git. Each folder where it appears has its own `.gitignore`, so the root stays free of files.
- No outside Rust packages without a written reason in this file. So far there are none.
