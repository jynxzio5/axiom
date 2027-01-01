// Finds axiom.exe and asks it.

const { execFile } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const vscode = require("vscode");

const NAME = process.platform === "win32" ? "axiom.exe" : "axiom";
// Far more than any program needs; only a fault of the compiler takes this long.
const SECONDS = 20;
const LARGEST_ANSWER = 256 * 1024 * 1024;

class Compiler {
  #changed = new vscode.EventEmitter();
  #listener;
  #asked = false;
  #found;

  constructor() {
    this.onChange = this.#changed.event;
    this.#listener = vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration("axiom.path")) {
        this.#asked = false;
        this.#found = undefined;
        this.#changed.fire();
      }
    });
  }

  dispose() {
    this.#listener.dispose();
    this.#changed.dispose();
  }

  // The path of axiom.exe, or nothing.
  find() {
    if (!this.#found || !isFile(this.#found)) {
      this.#found = this.#search();
    }
    return this.#found;
  }

  #search() {
    const chosen = vscode.workspace.getConfiguration("axiom").get("path", "").trim();
    if (chosen) {
      return isFile(chosen) ? chosen : undefined;
    }
    const folders = (process.env.PATH ?? "").split(path.delimiter).filter(Boolean);
    return [...folders.map((folder) => path.join(folder, NAME)), ...ownSource()].find(isFile);
  }

  // The same, and asks once where it is when it can't be found.
  findOrAsk() {
    const found = this.find();
    if (!found && !this.#asked) {
      this.#asked = true;
      const chosen = vscode.workspace.getConfiguration("axiom").get("path", "").trim();
      const problem = chosen ? `There is no Axiom compiler at ${chosen}.` : "The Axiom compiler (axiom.exe) wasn't found, so mistakes and explanations can't be shown.";
      vscode.window.showWarningMessage(problem, "Choose axiom.exe").then((answer) => answer && this.choose());
    }
    return found;
  }

  async choose() {
    const files = await vscode.window.showOpenDialog({ title: "Where is axiom.exe?", openLabel: "Use this compiler", filters: process.platform === "win32" ? { Programs: ["exe"] } : undefined });
    if (files?.length) {
      await vscode.workspace.getConfiguration("axiom").update("path", files[0].fsPath, vscode.ConfigurationTarget.Global);
    }
  }

  // What `axiom inspect` says about a file; `place` is `line:column` in the compiler's way of counting. `files` are
  // those the editor has changed, as pairs of path and text.
  async inspect(file, files, place) {
    const sent = files.map(([name, text]) => `${name}\n${Buffer.byteLength(text)}\n${text}`).join("");
    const answer = await this.#ask(place ? ["inspect", file, place] : ["inspect", file], sent);
    return answer === undefined ? undefined : JSON.parse(answer);
  }

  // The source of a module of the standard library.
  source(module) {
    return this.#ask(["source", module], "");
  }

  #ask(args, input) {
    const program = this.findOrAsk();
    if (!program) {
      return Promise.resolve(undefined);
    }
    return new Promise((resolve) => {
      const options = { cwd: os.tmpdir(), timeout: SECONDS * 1000, maxBuffer: LARGEST_ANSWER, windowsHide: true };
      const child = execFile(program, args, options, (error, output, messages) => {
        if (error) {
          // An older compiler, or a fault in it. The next change of the text asks again.
          console.error(`axiom ${args.join(" ")}: ${messages || error.message}`);
        }
        resolve(error ? undefined : output);
      });
      // It may end before it has read everything.
      child.stdin.on("error", () => {});
      child.stdin.end(input);
    });
  }
}

// People who work on Axiom itself want the compiler they have just built.
function ownSource() {
  if (!vscode.workspace.isTrusted) {
    return [];
  }
  const folders = (vscode.workspace.workspaceFolders ?? []).map((folder) => folder.uri.fsPath);
  const own = folders.filter((folder) => fs.existsSync(path.join(folder, "compiler", "crates", "axiom_cli")));
  return own.flatMap((folder) => ["release", "debug"].map((kind) => path.join(folder, "compiler", "target", kind, NAME)));
}

function isFile(file) {
  return fs.statSync(file, { throwIfNoEntry: false })?.isFile() ?? false;
}

module.exports = { Compiler };
