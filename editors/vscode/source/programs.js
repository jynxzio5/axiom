// Keeps what the compiler says about every open Axiom file, and shows its messages.

const os = require("node:os");
const path = require("node:path");
const vscode = require("vscode");
const { LIBRARY } = require("./library");
const { linesAt, linesOf, rangeOf, same, uriOf } = require("./places");

// After the last key, before the compiler is asked about this file, and about the other open ones, which may use it.
const PAUSE = 120;
const PAUSE_OTHERS = 600;

class Programs {
  #compiler;
  #states = new Map();
  #messages = vscode.languages.createDiagnosticCollection("axiom");
  #listeners = [];
  // Counts the changes of any Axiom file; an older answer is out of date.
  #changes = 0;

  constructor(compiler) {
    this.#compiler = compiler;
  }

  start() {
    const { workspace } = vscode;
    const files = workspace.createFileSystemWatcher("**/*.ax");
    this.#listeners = [
      workspace.onDidOpenTextDocument((document) => this.#soon(document, 0)),
      workspace.onDidChangeTextDocument(({ document, contentChanges }) => contentChanges.length > 0 && this.#changed(document)),
      workspace.onDidCloseTextDocument((document) => this.#forget(document)),
      workspace.onDidSaveTextDocument((document) => this.#changed(document)),
      this.#compiler.onChange(() => this.#all(0)),
      files,
      // Agents and other programs write files too.
      files.onDidChange((uri) => this.#written(uri)),
      files.onDidCreate((uri) => this.#written(uri)),
      files.onDidDelete((uri) => this.#written(uri)),
    ];
    this.#all(0);
  }

  dispose() {
    this.#listeners.forEach((listener) => listener.dispose());
    this.#states.forEach((state) => clearTimeout(state.timer));
    this.#messages.dispose();
  }

  // The answer for the text as it is now: `problems`, `declarations`, `names` of this file, `files`, `outline`.
  async of(document) {
    const state = this.#state(document);
    clearTimeout(state.timer);
    if (state.changes !== this.#changes) {
      state.changes = this.#changes;
      state.answer = this.#ask(document, state);
    }
    return state.answer;
  }

  // What fits at a position.
  fitting(document, place) {
    return this.#compiler.inspect(fileOf(document), openFiles(document), place);
  }

  // Everything about the program in a file that may not be open.
  inspect(file) {
    return this.#compiler.inspect(file, openFiles());
  }

  async #ask(document, state) {
    const { changes } = state;
    const file = fileOf(document);
    const answer = await this.#compiler.inspect(file, openFiles(document));
    if (answer) {
      answer.names = answer.files.find((f) => f.file.toLowerCase() === file.replaceAll("\\", "/").toLowerCase())?.names ?? [];
    }
    if (changes === this.#changes && this.#states.get(document.uri.toString()) === state) {
      state.shown = answer;
      this.#show();
    }
    return answer;
  }

  #state(document) {
    const key = document.uri.toString();
    if (!this.#states.has(key)) {
      this.#states.set(key, { document });
    }
    return this.#states.get(key);
  }

  #soon(document, pause) {
    if (document.languageId === "axiom") {
      const state = this.#state(document);
      clearTimeout(state.timer);
      state.timer = setTimeout(() => this.of(document), pause);
    }
  }

  #all(pause) {
    this.#changes++;
    vscode.workspace.textDocuments.forEach((document) => this.#soon(document, pause));
  }

  #changed(document) {
    if (document.languageId === "axiom") {
      this.#all(PAUSE_OTHERS);
      this.#soon(document, PAUSE);
    }
  }

  // The editor reports a file it has open itself.
  #written(uri) {
    if (!vscode.workspace.textDocuments.some((document) => same(document.uri, uri))) {
      this.#all(PAUSE_OTHERS);
    }
  }

  #forget(document) {
    const key = document.uri.toString();
    clearTimeout(this.#states.get(key)?.timer);
    if (this.#states.delete(key)) {
      this.#show();
    }
  }

  // A file that is open speaks for itself; the messages about other files come from the programs that use them.
  #show() {
    const files = new Map();
    for (const { document, shown } of this.#states.values()) {
      // The library has no mistakes that its reader could do something about.
      for (const problem of document.uri.scheme === LIBRARY ? [] : shown?.problems ?? []) {
        const uri = isOf(problem, document) ? document.uri : uriOf(problem.file, "");
        if (!same(uri, document.uri) && [...this.#states.values()].some((state) => same(state.document.uri, uri))) {
          continue;
        }
        const key = uri.toString();
        const known = files.get(key) ?? { uri, problems: new Map() };
        known.problems.set(JSON.stringify(problem), problem);
        files.set(key, known);
      }
    }
    this.#messages.clear();
    for (const { uri, problems } of files.values()) {
      const lines = linesAt(uri);
      this.#messages.set(uri, [...problems.values()].map((problem) => messageOf(problem, lines)));
    }
  }
}

// What a fix does, in a few words. The editor shows where.
function fixOf({ edits, fix }) {
  if (edits.length !== 1 || !/^(replace|insert|delete) /.test(fix)) {
    return fix;
  }
  const [{ text, empty }] = edits;
  if (!empty) {
    return text ? `replace with \`${text}\`` : "delete this";
  }
  return text.endsWith("\n") ? `insert the line \`${text.trim()}\`` : `insert \`${text.trim()}\``;
}

function messageOf(problem, lines) {
  const message = new vscode.Diagnostic(rangeOf(problem, lines), `${problem.wrong}\nFix: ${fixOf(problem)}`, vscode.DiagnosticSeverity.Error);
  message.source = "axiom";
  message.code = problem.code;
  return message;
}

// The path under which the compiler knows a file.
function fileOf(document) {
  const { scheme, path: inside, fsPath } = document.uri;
  if (scheme === LIBRARY) {
    return inside.slice(1);
  }
  return scheme === "file" ? fsPath : path.join(os.tmpdir(), `${path.basename(inside)}.ax`);
}

// The given file, and those that differ from what is on the disk.
function openFiles(document) {
  const files = vscode.workspace.textDocuments.filter((d) => d === document || (d.languageId === "axiom" && d.isDirty && d.uri.scheme === "file"));
  return files.map((d) => [fileOf(d), d.getText()]);
}

function isOf(problem, document) {
  return problem.file.toLowerCase() === fileOf(document).replaceAll("\\", "/").toLowerCase();
}

// The number of the declaration behind the name at a position, and the range of that name.
function nameAt(answer, document, position) {
  const lines = linesOf(document);
  for (const [line, column, end, declaration] of answer?.names ?? []) {
    if (line === position.line + 1) {
      const range = rangeOf({ line, column, end_line: line, end_column: end }, lines);
      if (range.contains(position)) {
        return { range, number: declaration, declaration: answer.declarations[declaration] };
      }
    }
  }
  return undefined;
}

module.exports = { Programs, fixOf, isOf, nameAt };
