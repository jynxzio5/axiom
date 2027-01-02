# Axiom for VS Code

For the [Axiom language](https://github.com/jynxzio5/axiom), in VS Code and editors built on it, such as Cursor.

- Colours, and the Axiom logo in front of `.ax` files.
- Mistakes while you type, each with its exact fix. `Ctrl+.` applies it. Everything comes from the real compiler, so the editor never says something else than `axiom check`.
- Explanations when the mouse rests on a name, also for the standard library.
- `F12` goes to a declaration, also into the standard library. `Shift+F12` finds all uses, `F2` renames.
- Suggestions while you type, the outline of a file with its tests, and the types of variables behind their names (`axiom.typeHints` turns them off).
- The play button at the top right builds the program and starts it in the terminal. The arrow next to it has "with Arguments" and "Build".

## Installing

The extension needs the compiler, `axiom.exe`, from the [newest release](https://github.com/jynxzio5/axiom/releases). It is looked for in `PATH`, and in the open folder if that is Axiom's own source code. Otherwise choose it once with the command "Axiom: Choose axiom.exe...".

```text
code --install-extension axiom-0.1.1.vsix         or cursor --install-extension ...
```

## What isn't there

There is no formatter and no debugger yet.

## For people who work on it

It is plain JavaScript without packages.

```text
node tools/pack.js             writes build/axiom-<version>.vsix
node --test tests/*.test.js    checks the files of the extension
node tests/editor/start.js     opens a real editor with a program and tries everything in it
```

The last one takes the editor in `AXIOM_EDITOR`, or VS Code or Cursor where they are usually installed, with settings of its own. The compiler has to be built first.
