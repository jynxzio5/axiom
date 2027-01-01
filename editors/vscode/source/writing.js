// Helps to write a program: what fits at the cursor, the compiler's fixes, and renaming.

const vscode = require("vscode");
const { linesOf, placeOf, rangeOf } = require("./places");
const { fixOf, isOf, nameAt } = require("./programs");
const { explanation, uses } = require("./reading");

const ALL = vscode.CodeActionKind.SourceFixAll.append("axiom");
const FIXES = [vscode.CodeActionKind.QuickFix, ALL];
const NAME = /^[\p{L}_][\p{L}\p{N}_]*$/u;
const LONGEST_TITLE = 100;

const KINDS = {
  module: vscode.CompletionItemKind.Module,
  type: vscode.CompletionItemKind.Struct,
  interface: vscode.CompletionItemKind.Interface,
  function: vscode.CompletionItemKind.Function,
  method: vscode.CompletionItemKind.Method,
  constant: vscode.CompletionItemKind.Constant,
  field: vscode.CompletionItemKind.Field,
  variant: vscode.CompletionItemKind.EnumMember,
  variable: vscode.CompletionItemKind.Variable,
  parameter: vscode.CompletionItemKind.Variable,
  "type parameter": vscode.CompletionItemKind.TypeParameter,
};

// What is closest to the cursor comes first.
const ORDER = ["field", "variable", "parameter", "variant", "method", "function", "constant", "module", "type parameter", "type", "interface"];

function completion(programs) {
  return {
    async provideCompletionItems(document, position) {
      const answer = await programs.fitting(document, placeOf(document, position));
      const before = document.lineAt(position.line).text.slice(0, position.character);
      const typed = /[\p{L}\p{N}_]*$/u.exec(before)[0].length;
      const after = /^[\p{L}\p{N}_]*/u.exec(document.lineAt(position.line).text.slice(position.character))[0].length;
      const word = new vscode.Range(position.translate(0, -typed), position.translate(0, after));
      const called = document.lineAt(position.line).text[word.end.character] === "(";
      return answer?.fitting.map(([text, number]) => suggestion(text, answer.declarations[number], word, called));
    },
  };
}

function suggestion(text, declaration, word, called) {
  const item = new vscode.CompletionItem(text, declaration ? KINDS[declaration.kind] : vscode.CompletionItemKind.Keyword);
  item.range = word;
  item.sortText = `${String.fromCharCode(97 + (declaration ? ORDER.indexOf(declaration.kind) : ORDER.length))}${text}`;
  if (declaration) {
    item.documentation = explanation(declaration);
    item.detail = declaration.type || undefined;
    const values = valuesOf(declaration);
    if (values !== undefined && !called) {
      // The cursor goes between the parentheses when there is something to write there.
      item.insertText = new vscode.SnippetString(`${text.replaceAll("$", "\\$")}(${values ? "$0" : ""})`);
    }
  }
  return item;
}

// Whether a function or variant takes values in parentheses, or nothing if it has none.
function valuesOf({ kind, text, name }) {
  if (kind === "function" || kind === "method") {
    return !/^(extern )?fn [^(]*\((mut |own )?(self)?\)/.test(text);
  }
  return kind === "variant" && text.startsWith(`${name}(`) ? true : undefined;
}

function titleOf(problem) {
  const line = fixOf(problem).replaceAll("\n", " ");
  const title = line[0].toUpperCase() + line.slice(1);
  return title.length > LONGEST_TITLE ? `${title.slice(0, LONGEST_TITLE - 3)}...` : title;
}

function editOf(document, problems) {
  const lines = linesOf(document);
  const edit = new vscode.WorkspaceEdit();
  const taken = [];
  for (const { edits } of problems) {
    const ranges = edits.map((e) => rangeOf(e, lines));
    // A fix that touches the place of another one waits for the next round.
    if (ranges.every((range) => !taken.some((other) => other.intersection(range)))) {
      taken.push(...ranges);
      edits.forEach((e, i) => edit.replace(document.uri, ranges[i], e.text));
    }
  }
  return edit;
}

function fixes(programs) {
  return {
    async provideCodeActions(document, range, context) {
      const answer = await programs.of(document);
      const lines = linesOf(document);
      const problems = (answer?.problems ?? []).filter((problem) => isOf(problem, document) && problem.edits.length > 0);
      const wanted = (kind) => !context.only || context.only.contains(kind);
      const actions = [];
      if (wanted(vscode.CodeActionKind.QuickFix)) {
        for (const problem of problems.filter((p) => rangeOf(p, lines).intersection(range))) {
          const action = new vscode.CodeAction(titleOf(problem), vscode.CodeActionKind.QuickFix);
          const place = rangeOf(problem, lines);
          action.edit = editOf(document, [problem]);
          action.diagnostics = context.diagnostics.filter((d) => d.source === "axiom" && d.code === problem.code && d.range.isEqual(place));
          action.isPreferred = true;
          actions.push(action);
        }
      }
      if (context.only && wanted(ALL) && problems.length > 0) {
        const action = new vscode.CodeAction("Fix everything the compiler has an exact fix for", ALL);
        action.edit = editOf(document, problems);
        actions.push(action);
      }
      return actions;
    },
  };
}

function rename(programs) {
  const nameToChange = async (document, position) => {
    const name = nameAt(await programs.of(document), document, position);
    if (!name?.declaration.file || name.declaration.library || name.declaration.kind === "module" || name.declaration.name === "self") {
      throw new Error(name ? `\`${name.declaration.name}\` can't be renamed here.` : "There is no name here.");
    }
    return name;
  };
  return {
    async prepareRename(document, position) {
      return (await nameToChange(document, position)).range;
    },
    async provideRenameEdits(document, position, text, token) {
      if (!NAME.test(text)) {
        throw new Error(`\`${text}\` is not a name: it consists of letters, digits and \`_\`.`);
      }
      const name = await nameToChange(document, position);
      const { places, right } = await uses(programs, document, name, token);
      if (!right) {
        throw new Error("Solve the mistakes first. Until then the compiler may not see every use of this name.");
      }
      const edit = new vscode.WorkspaceEdit();
      places.forEach((place) => edit.replace(place.uri, place.range, text));
      return edit;
    },
  };
}

module.exports = { completion, fixes, FIXES, rename };
