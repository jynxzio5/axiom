// Builds and starts programs in a terminal of the editor.

const fs = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");

const MAIN = /^fn main\(/m;

// The program that a file belongs to: itself, or the `main.ax` in its folder or one above.
function programOf(document) {
  if (MAIN.test(document.getText())) {
    return document.uri.fsPath;
  }
  let folder = path.dirname(document.uri.fsPath);
  while (true) {
    const main = path.join(folder, "main.ax");
    if (fs.existsSync(main)) {
      return main;
    }
    if (path.dirname(folder) === folder) {
      return undefined;
    }
    folder = path.dirname(folder);
  }
}

async function start(compiler, command, args) {
  const document = vscode.window.activeTextEditor?.document;
  if (document?.languageId !== "axiom" || document.uri.scheme !== "file") {
    vscode.window.showInformationMessage("Open the Axiom program you want to start, and save it once.");
    return;
  }
  const program = programOf(document);
  if (!program) {
    vscode.window.showErrorMessage("This file has no `fn main()`, and there is no main.ax in its folder or above.");
    return;
  }
  const axiom = compiler.findOrAsk();
  if (!axiom) {
    return;
  }
  for (const open of vscode.workspace.textDocuments.filter((d) => d.languageId === "axiom" && d.isDirty && !d.isUntitled)) {
    await open.save();
  }
  const title = `${command} ${path.basename(path.dirname(program))}/${path.basename(program)}`;
  const execution = new vscode.ProcessExecution(axiom, [command, program, ...args], { cwd: path.dirname(program) });
  const folder = vscode.workspace.getWorkspaceFolder(document.uri) ?? vscode.TaskScope.Workspace;
  const task = new vscode.Task({ type: "axiom", command, program }, folder, title, "Axiom", execution, []);
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, focus: command === "run", clear: true, panel: vscode.TaskPanelKind.Shared, showReuseMessage: false };
  await vscode.tasks.executeTask(task);
}

// Words as on a command line: parts in quotes stay together.
function words(text) {
  return [...text.matchAll(/"([^"]*)"|[^\s"]+/g)].map((match) => match[1] ?? match[0]);
}

function commands(compiler, memory) {
  const register = vscode.commands.registerCommand;
  return [
    register("axiom.run", () => start(compiler, "run", [])),
    register("axiom.build", () => start(compiler, "build", [])),
    register("axiom.runWithArguments", async () => {
      const text = await vscode.window.showInputBox({ title: "Arguments for the program", value: memory.get("arguments", ""), placeHolder: 'notes.txt "two words"' });
      if (text !== undefined) {
        await memory.update("arguments", text);
        await start(compiler, "run", words(text));
      }
    }),
  ];
}

module.exports = { commands, programOf, words };
