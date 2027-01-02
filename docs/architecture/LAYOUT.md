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
| `assets/readme/` | The pictures of the start page. `roadmap.svg` follows the steps in `docs/roadmap/ROADMAP.md`, `speed.svg` the table there, and `tasks.png` is `examples/tasks`, drawn by `test.save_picture`. |
| `compiler/source/` | The compiler. `axiom.ax` is the command, and every stage has a folder, see below. |
| `runtime/source/` | The small native library linked into every Axiom program: memory, texts, numbers, sorting, output, threads. |
| `std/` | The standard library, written in Axiom. One file each. |
| `packages/` | The parts of the standard library that need several files, one folder each. `ui/ui.ax` is what programs see as `std.ui`; the files next to it are private. So far: `canvas/`, `http/`, `net/` and `ui/`. |
| `editors/` | Support for editors, one folder each. |
| `editors/vscode/` | The extension for VS Code and editors built on it. `package.json` says what it adds, `source/` is the code, `syntaxes/` the colours, `icons/` the logo in the forms the editor needs, `tests/` its tests, `tools/` the script that packs it. The finished `.vsix` file goes to `build/`. |
| `examples/` | Example programs, one folder each with a `main.ax`. Each one is built and run by the tests. |
| `benchmarks/` | Programs that measure speed, one folder each: the same task as `main.ax` and as `main.rs`, to compare with Rust. |
| `tools/` | Programs for people who work on Axiom, written in Axiom, one folder each. |
| `tools/release/` | Builds the compiler and the runtime with themselves, and the folder with everything a user needs. |
| `tools/test/` | Runs all tests. |
| `tools/benchmark/` | Runs everything in `benchmarks/` and writes a table. |
| `tests/run/` | Programs that must compile and print exactly what the `.out` file next to them says; an `.in` file is what the user types. A program of several files is a folder with a `main.ax`, and its C libraries are in `lib/`. |
| `tests/errors/` | Programs that must be rejected with exactly the messages in the `.err` file next to them. |
| `tests/freestanding/` | Programs without the runtime. The first line of each names the options of `axiom build`; the `.out` file has its output and exit code, the `.err` file the messages of one that must be rejected. |
| `tests/building/` | Programs for what `axiom build` does with a whole program: icon and version, `--private`, and what it keeps for the next build. |
| `tests/testing/` | Programs and modules with tests of their own. The `.out` file next to each has what `axiom test` says about it. |
| `tests/stops/` | Programs with bugs that must stop with exactly the messages in the `.err` file next to them. |

## The compiler

Each folder of `compiler/source/` may only use the ones above it in this list.

| Folder | Job |
|---|---|
| `diagnostics/` | Source files, positions, and messages: place, what is wrong, exact fix; as text or JSON. |
| `syntax/` | Text to tokens to syntax tree. |
| `check/` | Names, types, ownership and borrows; turns the syntax tree into a typed program. |
| `codegen/` | Typed program to LLVM IR, then machine code and the linked `.exe`. |
| `command/` | What the `axiom` command does: `build`, `test`, and `inspect` for editors. |

## Rules

- File and folder names are lower case with `_`, except `README.md`, `SPEC.md` and `LAYOUT.md`-style documents.
- Programs that test Axiom itself sit in `tests/`, and what runs them in `tools/test/`. In a program written in Axiom, a `test` stands in the file with the code it tests.
- Build output only ever goes into a `build/` folder: next to a program, or in the folder of an editor's extension. Only what `axiom check` remembers lies elsewhere, in `%LOCALAPPDATA%\Axiom\checked`, because checking a program writes nothing into its folder.
- Build output never goes into git. Each folder where it appears has its own `.gitignore`, so the root stays free of files.
- Nothing from others without a written reason in this file. So far that is LLVM, which turns LLVM IR into machine code and links it, small helpers from Microsoft's C library such as `sin`, and what Windows itself has.
