// Turns the compiler's places into the editor's. The compiler counts lines and characters from 1 and includes the last
// character; the editor counts from 0, in units of UTF-16, and doesn't.

const fs = require("node:fs");
const vscode = require("vscode");
const { libraryUri } = require("./library");

// How many units of UTF-16 the first `count` characters take.
function unitsOf(line, count) {
  let units = 0;
  for (let i = 0; i < count && units < line.length; i++) {
    units += line.codePointAt(units) > 0xffff ? 2 : 1;
  }
  return units;
}

// The editor's range of a place, in a text given as a function from line number to line.
function rangeOf(place, lineAt) {
  const start = new vscode.Position(place.line - 1, unitsOf(lineAt(place.line - 1), place.column - 1));
  const end = place.empty ? start : new vscode.Position(place.end_line - 1, unitsOf(lineAt(place.end_line - 1), place.end_column));
  return new vscode.Range(start, end);
}

// A position of the editor as `line:column` for the compiler.
function placeOf(document, position) {
  const before = document.lineAt(position.line).text.slice(0, position.character);
  return `${position.line + 1}:${[...before].length + 1}`;
}

function linesOf(document) {
  return (line) => (line < document.lineCount ? document.lineAt(line).text : "");
}

// The lines of any file: those in the editor if it is open there, otherwise those on the disk.
function linesAt(uri) {
  const open = vscode.workspace.textDocuments.find((document) => same(document.uri, uri));
  if (open) {
    return linesOf(open);
  }
  let lines = [];
  try {
    lines = fs.readFileSync(uri.fsPath, "utf8").replace(/^\uFEFF/, "").split(/\r?\n/);
  } catch {
    // It was deleted in the meantime.
  }
  return (line) => lines[line] ?? "";
}

// Where a file of the compiler's answer is. The library's own files have no full path, they are inside the compiler.
function uriOf(file, module) {
  return /^([A-Za-z]:)?[\\/]/.test(file) ? vscode.Uri.file(file) : libraryUri(file, module);
}

function same(a, b) {
  return a.toString().toLowerCase() === b.toString().toLowerCase();
}

module.exports = { linesAt, linesOf, placeOf, rangeOf, same, unitsOf, uriOf };
