// Shows the source of the standard library, which is inside the compiler.

const vscode = require("vscode");

const LIBRARY = "axiom-library";

function libraryUri(file, module) {
  return vscode.Uri.from({ scheme: LIBRARY, path: `/${file}`, query: module });
}

function library(compiler) {
  return {
    async provideTextDocumentContent(uri) {
      return (await compiler.source(uri.query)) ?? "// The Axiom compiler didn't answer.\n";
    },
  };
}

module.exports = { LIBRARY, library, libraryUri };
