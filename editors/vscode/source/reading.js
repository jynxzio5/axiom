// Helps to read a program: explanations, the way to declarations and uses, the outline, and the types of variables.

const fs = require("node:fs/promises");
const vscode = require("vscode");
const { linesAt, linesOf, rangeOf, same, uriOf } = require("./places");
const { nameAt } = require("./programs");

const MAIN = /^fn main\(/m;
const AT_ONCE = 8;
const LOCAL = ["variable", "parameter", "type parameter"];

const SYMBOLS = {
  type: vscode.SymbolKind.Struct,
  interface: vscode.SymbolKind.Interface,
  function: vscode.SymbolKind.Function,
  test: vscode.SymbolKind.Event,
  method: vscode.SymbolKind.Method,
  constant: vscode.SymbolKind.Constant,
  field: vscode.SymbolKind.Field,
  variant: vscode.SymbolKind.EnumMember,
};

// The explanation of a declaration, also shown next to suggestions.
function explanation(declaration) {
  const text = new vscode.MarkdownString();
  text.appendCodeblock(declaration.text, "axiom");
  const from = [declaration.owner && `\`${declaration.owner}\``, declaration.kind !== "module" && declaration.module && `\`${declaration.module}\``].filter(Boolean);
  if (from.length > 0) {
    text.appendMarkdown(`${declaration.kind} of ${from.join(" in ")}\n\n`);
  }
  // Comments are text, they have no pictures to load.
  text.appendMarkdown(declaration.comment.replaceAll("![", "!\\["));
  return text;
}

function hover(programs) {
  return {
    async provideHover(document, position) {
      const name = nameAt(await programs.of(document), document, position);
      return name && new vscode.Hover(explanation(name.declaration), name.range);
    },
  };
}

function locationOf(declaration) {
  const uri = uriOf(declaration.file, declaration.module);
  return new vscode.Location(uri, rangeOf(declaration, declaration.library ? () => "" : linesAt(uri)));
}

function definition(programs) {
  return {
    async provideDefinition(document, position) {
      const declaration = nameAt(await programs.of(document), document, position)?.declaration;
      if (!declaration?.file) {
        return undefined;
      }
      const location = locationOf(declaration);
      // The line is enough to find a name in the library, whose lines contain only simple characters.
      return declaration.library ? new vscode.Location(location.uri, new vscode.Position(declaration.line - 1, declaration.column - 1)) : location;
    },
  };
}

function highlights(programs) {
  return {
    async provideDocumentHighlights(document, position) {
      const answer = await programs.of(document);
      const name = nameAt(answer, document, position);
      if (!name) {
        return undefined;
      }
      const lines = linesOf(document);
      return answer.names.filter((n) => n[3] === name.number).map(([line, column, end]) => new vscode.DocumentHighlight(rangeOf({ line, column, end_line: line, end_column: end }, lines)));
    },
  };
}

// Two answers number their declarations differently, but the place is the same.
function placeKey(declaration) {
  return `${declaration.file?.toLowerCase()}:${declaration.line}:${declaration.column}:${declaration.name}`;
}

// Every place in the open folders that means this declaration, and whether everything that was looked at is right.
async function uses(programs, document, name, token) {
  const answers = [await programs.of(document)];
  if (!LOCAL.includes(name.declaration.kind)) {
    const files = await vscode.workspace.findFiles("**/*.ax", "**/{build,target,node_modules}/**", undefined, token);
    const left = files.filter((uri) => !same(uri, document.uri));
    const work = async () => {
      for (let uri = left.pop(); uri && !token?.isCancellationRequested; uri = left.pop()) {
        const open = vscode.workspace.textDocuments.find((d) => same(d.uri, uri));
        const text = open ? open.getText() : await fs.readFile(uri.fsPath, "utf8").catch(() => "");
        // A module is seen through the programs that use it.
        if (MAIN.test(text)) {
          answers.push(await programs.inspect(uri.fsPath));
        }
      }
    };
    await Promise.all(Array.from({ length: AT_ONCE }, work));
  }
  const key = placeKey(name.declaration);
  const places = new Map();
  let right = true;
  for (const answer of answers.filter(Boolean)) {
    const numbers = new Set(answer.declarations.flatMap((declaration, number) => (placeKey(declaration) === key ? [number] : [])));
    let used = false;
    for (const { file, names } of answer.files) {
      const found = names.filter((n) => numbers.has(n[3]));
      if (found.length > 0) {
        used = true;
        const uri = same(uriOf(file, ""), document.uri) ? document.uri : uriOf(file, document.uri.query);
        const lines = linesAt(uri);
        for (const [line, column, end] of found) {
          places.set(`${uri.toString().toLowerCase()}:${line}:${column}`, new vscode.Location(uri, rangeOf({ line, column, end_line: line, end_column: end }, lines)));
        }
      }
    }
    right &&= !used || answer.problems.length === 0;
  }
  return { places: [...places.values()], right };
}

function references(programs) {
  return {
    async provideReferences(document, position, context, token) {
      const name = nameAt(await programs.of(document), document, position);
      if (!name) {
        return undefined;
      }
      const { places } = await uses(programs, document, name, token);
      if (context.includeDeclaration || !name.declaration.file) {
        return places;
      }
      const declared = locationOf(name.declaration);
      return places.filter((place) => !(same(place.uri, declared.uri) && place.range.isEqual(declared.range)));
    },
  };
}

function outline(programs) {
  return {
    async provideDocumentSymbols(document) {
      const answer = await programs.of(document);
      const lines = linesOf(document);
      const symbol = (part) => {
        const { name, kind, text, ...place } = answer.declarations[part.declaration];
        const detail = ["function", "method"].includes(kind) ? text.slice(text.indexOf("(")) : kind === "field" ? text.slice(name.length + 2) : "";
        const range = rangeOf(part, lines);
        const own = rangeOf(place, lines);
        const found = new vscode.DocumentSymbol(name, detail, text.startsWith("enum ") ? vscode.SymbolKind.Enum : SYMBOLS[kind], range.union(own), own);
        found.children = part.parts.map(symbol);
        return found;
      };
      return answer?.outline.map(symbol);
    },
  };
}

// `let count` is shown as `let count: int`.
function typeHints(programs) {
  const changed = new vscode.EventEmitter();
  vscode.workspace.onDidChangeConfiguration((event) => event.affectsConfiguration("axiom.typeHints") && changed.fire());
  return {
    onDidChangeInlayHints: changed.event,
    async provideInlayHints(document, range) {
      if (!vscode.workspace.getConfiguration("axiom", document).get("typeHints")) {
        return [];
      }
      const answer = await programs.of(document);
      const lines = linesOf(document);
      const hints = [];
      for (const [line, column, end, number] of answer?.names ?? []) {
        const declaration = answer.declarations[number];
        const here = declaration.kind === "variable" && declaration.line === line && declaration.column === column;
        if (here && line > range.start.line && line <= range.end.line + 1 && !declaration.type.includes("?")) {
          const place = rangeOf({ line, column, end_line: line, end_column: end }, lines);
          hints.push(new vscode.InlayHint(place.end, `: ${declaration.type}`, vscode.InlayHintKind.Type));
        }
      }
      return hints;
    },
  };
}

module.exports = { definition, explanation, highlights, hover, LOCAL, outline, references, typeHints, uses };
