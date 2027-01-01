// Where the editor starts the extension: connects its parts with the editor.

const vscode = require("vscode");
const { Compiler } = require("./compiler");
const { Programs } = require("./programs");
const { library, LIBRARY } = require("./library");
const reading = require("./reading");
const running = require("./running");
const writing = require("./writing");

const AXIOM = [
  { language: "axiom", scheme: "file" },
  { language: "axiom", scheme: "untitled" },
  { language: "axiom", scheme: LIBRARY },
];

function activate(context) {
  const compiler = new Compiler();
  const programs = new Programs(compiler);
  const languages = vscode.languages;
  context.subscriptions.push(
    compiler,
    programs,
    vscode.workspace.registerTextDocumentContentProvider(LIBRARY, library(compiler)),
    languages.registerHoverProvider(AXIOM, reading.hover(programs)),
    languages.registerDefinitionProvider(AXIOM, reading.definition(programs)),
    languages.registerDocumentHighlightProvider(AXIOM, reading.highlights(programs)),
    languages.registerReferenceProvider(AXIOM, reading.references(programs)),
    languages.registerDocumentSymbolProvider(AXIOM, reading.outline(programs)),
    languages.registerInlayHintsProvider(AXIOM, reading.typeHints(programs)),
    languages.registerCompletionItemProvider(AXIOM, writing.completion(programs), "."),
    languages.registerCodeActionsProvider(AXIOM, writing.fixes(programs), { providedCodeActionKinds: writing.FIXES }),
    languages.registerRenameProvider(AXIOM, writing.rename(programs)),
    vscode.commands.registerCommand("axiom.choosePath", () => compiler.choose()),
    ...running.commands(compiler, context.workspaceState)
  );
  programs.start();
}

module.exports = { activate };
