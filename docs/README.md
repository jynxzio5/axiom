<p align="center">
  <img src="../assets/readme/hero.svg" alt="Axiom, a programming language for AI agents" width="100%">
</p>

<p align="center">
  <a href="#start"><b>Start</b></a> &nbsp;·&nbsp;
  <a href="spec/SPEC.md"><b>Language</b></a> &nbsp;·&nbsp;
  <a href="library/STD.md"><b>Library</b></a> &nbsp;·&nbsp;
  <a href="library/UI.md"><b>User interfaces</b></a> &nbsp;·&nbsp;
  <a href="library/NET.md"><b>Network</b></a> &nbsp;·&nbsp;
  <a href="../editors/vscode/README.md"><b>VS Code</b></a> &nbsp;·&nbsp;
  <a href="#roadmap"><b>Roadmap</b></a>
</p>

Axiom is a general-purpose language for AI agents to write. Its goal is the fewest total tokens to working code: fewer mistakes and fewer retries, not the shortest syntax. It has its own compiler, written in Axiom itself, and makes native programs through LLVM. This is the alpha, for Windows.

```axiom
use std.fs

// The words of a file, the most frequent first.
fn top_words(path: str) -> Result[List[str], fs.Error] {
    let text = fs.read_text(path)?
    var counts = Map[str, int]()
    for word in text.to_lower().split(" ") {
        let before = counts.get(word).unwrap_or(0)
        counts.set(word.clone(), before + 1)
    }
    var words = counts.keys()
    words.sort_by(fn(word: str) -> int { return -counts[word] })
    return ok(words)
}

fn main() {
    match top_words("poem.txt") {
        ok(words) => print("{words}")
        err(error) => eprint("{error}")
    }
}
```

```text
poem.txt: the sea the sky and the sea again

> axiom run main.ax
[the, sea, sky, and, again]
```

## Mistakes come with their fix

A message names the exact place, what is wrong and what to write instead. An agent applies it without guessing, and `--json` gives the same as data. Habits from other languages are known, too:

```text
error[unknown-sign] habit.ax:3:17-3:18
    if age > 18 && age < 65 {
                ^^
wrong: Axiom has no `&&`; it is written `and`
fix: replace 3:17-3:18 with `and`

error[moved-value] moved.ax:4:13-4:17
    print("{names.len()} names, {guests.len()} guests")
            ^^^^^
wrong: `names` was given away at 3:18
fix: give away a copy there: insert `.clone()` at 3:23
```

## What makes it different

| Idea | What it means |
|---|---|
| **One obvious way** | There is one way to write each thing, so there is less to choose and less to get wrong. |
| **Nothing hidden** | No exceptions and no null: errors and missing values are in the type. A number that doesn't fit stops the program instead of going on with a wrong one. |
| **Safe memory, no lifetimes** | The compiler checks who owns a value. Borrows are never stored, so there is nothing to annotate, and there is no garbage collector. |
| **One small file** | `axiom build` writes one `.exe` that needs nothing but Windows, with [its own icon and version](spec/SPEC.md#the-finished-program). What a program doesn't use isn't in it. |
| **All in one place** | [User interfaces](library/UI.md), [painting](library/CANVAS.md), [web servers and requests, WebSockets, JSON](library/NET.md), [threads, files and other programs](library/STD.md) come with the language. C libraries can be [called directly](spec/SPEC.md#calling-c). |

## Apps, drawn on the graphics card

<p align="center">
  <img src="../assets/readme/tasks.png" alt="A list of tasks with an input, a filter and checkboxes, drawn by Axiom" width="480">
</p>

Axiom draws every control itself. This is [`examples/tasks`](../examples/tasks/main.ax): 107 lines of Axiom, one file of 229 KB. A program can test its own window without opening it.

## Fast

<p align="center">
  <img src="../assets/readme/speed.svg" alt="Time of eleven tasks compared with Rust: seven are faster, two take about as long, messages between threads and recursive calls take longer" width="100%">
</p>

Seven of eleven tasks are faster than the same program in Rust, two take about as long, and two take longer. [Why, and all the numbers](roadmap/ROADMAP.md#speed-pass).

## Roadmap

<p align="center">
  <a href="roadmap/ROADMAP.md"><img src="../assets/readme/roadmap.svg" alt="Done: the alpha, closures and maps, threads, UI library, networking, speed pass, VS Code extension, self-hosting, low-level programming, tests in the language, checking only what changed. Next: Linux. Later: Mac. Last: the licence." width="100%"></a>
</p>

[The roadmap](roadmap/ROADMAP.md) has the goal of every step, and what was measured.

## Start

The quickest way on Windows x64 is the setup, `axiom-setup.exe`: it brings everything along, adds `axiom` to `PATH` and installs the extension for VS Code. It needs neither an administrator nor Visual Studio; only programs with [C code](spec/SPEC.md#calling-c) of their own do.

Without the setup, these are needed: Visual Studio's C++ tools with the Windows SDK (for linking), and the official LLVM 23 package. The compiler looks for LLVM in `AXIOM_LLVM`, then in `%LOCALAPPDATA%\Programs\LLVM`, then in `C:\Program Files\LLVM`.

1. Take the folder `axiom` from the [newest release](https://github.com/jynxzio5/axiom/releases). Its parts belong together, but it can be anywhere.
2. Add it to `PATH`, to write just `axiom`.
3. Write a program into `main.ax`:

```text
axiom check main.ax     finds the mistakes, each with its fix; --json for tools
axiom build main.ax     writes build/main.exe next to the program
axiom run main.ax a b   builds and runs it with the arguments a and b
axiom build --output dist/tool.exe main.ax
                        writes the program to another place
axiom main.ax a b       the same, shorter
axiom test main.ax      runs the tests in it and in its modules
axiom build --private main.ax
                        the program says nothing about its source; its messages have codes
axiom where main.ax 1FED28-AA8642
                        says what a code means
axiom source std.json   shows a module of the standard library
```

An agent needs to read only [the language](spec/SPEC.md) and [the standard library](library/STD.md). `examples/` has small complete programs.

## Working on Axiom

The compiler builds itself, so a finished one has to be there first, see [Start](#start). In the folder of the project:

```text
axiom run tools/release/release.ax        the new compiler, in tools/release/build/axiom/
axiom run tools/setup/pack.ax             the setup, in tools/setup/build/axiom-setup.exe; needs Node.js
axiom run tools/test/test.ax              every test, in a little over a minute
axiom run tools/test/test.ax run errors   some tests
axiom run tools/benchmark/benchmark.ax    compares the speed with Rust, if that is installed
```

After the first time, `tools/release` uses the compiler it has built before. `axiom run tools/test/test.ax --accept errors` writes the messages of today into the `.err` files of `tests/`; read the difference before keeping it.

What the compiler and the tools use of the language and its library has to exist in the release that builds them. So a new feature comes first, and its use in the compiler one release later.

How it is built: [the folder layout](architecture/LAYOUT.md) and [how a program becomes native code](architecture/COMPILER.md).

## Limits of the alpha

Windows x64 only. What the library can't do yet is at the end of each of its documents.
