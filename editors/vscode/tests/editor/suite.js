// Runs inside the editor. Every test says what it tries; the results go to the file in AXIOM_RESULT. With AXIOM_ONLY
// only the tests with this text in their name run.

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vscode = require("vscode");

const folder = () => vscode.workspace.workspaceFolders[0].uri.fsPath;
const ask = (command, ...args) => vscode.commands.executeCommand(`vscode.${command}`, ...args);
const wait = (time) => new Promise((resolve) => setTimeout(resolve, time));

async function open(name) {
  const document = await vscode.workspace.openTextDocument(path.join(folder(), name));
  await vscode.window.showTextDocument(document);
  return document;
}

// A new document that was never saved. `|` is the cursor.
async function write(content) {
  const at = content.indexOf("|");
  const document = await vscode.workspace.openTextDocument({ language: "axiom", content: content.replace("|", "") });
  await vscode.window.showTextDocument(document);
  return [document, document.positionAt(at)];
}

// The position inside the `count`th place where `word` stands.
function at(document, word, count = 1) {
  let index = -1;
  for (let i = 0; i < count; i++) {
    index = document.getText().indexOf(word, index + 1);
    assert.notEqual(index, -1, `${word} is not in the text`);
  }
  return document.positionAt(index + 1);
}

async function until(what, condition) {
  for (let i = 0; i < 100; i++) {
    const result = await condition();
    if (result) {
      return result;
    }
    await wait(100);
  }
  throw new Error(`waited too long for: ${what}`);
}

async function explained(document, position) {
  const [hover] = await ask("executeHoverProvider", document.uri, position);
  return hover?.contents.map((c) => c.value).join("\n") ?? "";
}

async function fitting(content) {
  const [document, position] = await write(content);
  const list = await ask("executeCompletionItemProvider", document.uri, position);
  return list.items.filter((item) => item.kind !== vscode.CompletionItemKind.Text);
}

const problemsOf = (document) => vscode.languages.getDiagnostics(document.uri).filter((d) => d.source === "axiom");
const linesOf = (places) => places.map((p) => `${path.basename((p.uri ?? p.targetUri).path)}:${(p.range ?? p.targetRange).start.line + 1}`).sort();

const TESTS = {
  async "a right program has no messages"() {
    const document = await open("main.ax");
    assert.equal(document.languageId, "axiom");
    await until("the first answer", () => explained(document, at(document, "total")));
    assert.deepEqual(problemsOf(document), []);
  },

  async "explanations"() {
    const document = await open("main.ax");
    assert.match(await explained(document, at(document, "LIMIT", 2)), /const LIMIT: int = 3[\s\S]*How many shapes/);
    assert.match(await explained(document, at(document, "area")), /fn area\(self\) -> float[\s\S]*method of `Shape` in `shapes`[\s\S]*surface/);
    assert.match(await explained(document, at(document, "fixed")), /fn fixed\(self, digits: int\) -> str[\s\S]*digits after the point/);
    assert.match(await explained(document, at(document, "list", 2)), /list: List\[shapes\.Shape\]/);
    assert.match(await explained(document, at(document, "env", 2)), /use std\.env[\s\S]*surroundings/);
    assert.equal(await explained(document, at(document, "words")), "");
  },

  async "the way to declarations"() {
    const document = await open("main.ax");
    assert.deepEqual(linesOf(await ask("executeDefinitionProvider", document.uri, at(document, "area"))), ["shapes.ax:8"]);
    // Behind characters that take two units each.
    assert.deepEqual(linesOf(await ask("executeDefinitionProvider", document.uri, at(document, "total", 2))), ["main.ax:8"]);
    const [library] = await ask("executeDefinitionProvider", document.uri, at(document, "args"));
    const source = await vscode.workspace.openTextDocument(library.uri ?? library.targetUri);
    assert.match(source.lineAt((library.range ?? library.targetRange).start.line).text, /fn args\(\) -> List\[str\]/);
    assert.equal(source.languageId, "axiom");
    assert.match(await explained(source, at(source, "args")), /The words after the program's name/);
    assert.deepEqual(problemsOf(source), []);
  },

  async "all uses, also from a module"() {
    const shapes = await open("shapes.ax");
    const found = await ask("executeReferenceProvider", shapes.uri, at(shapes, "Shape {"));
    assert.deepEqual(linesOf(found), ["main.ax:8", "shapes.ax:10", "shapes.ax:11", "shapes.ax:16", "shapes.ax:17", "shapes.ax:3", "square.ax:3", "square.ax:4"]);
    const highlights = await ask("executeDocumentHighlights", shapes.uri, at(shapes, "radius"));
    assert.equal(highlights.length, 3);
    assert.deepEqual(problemsOf(shapes), []);
  },

  async "the outline"() {
    const shapes = await open("shapes.ax");
    const outline = await ask("executeDocumentSymbolProvider", shapes.uri);
    assert.deepEqual(outline.map((s) => [s.name, s.children.map((c) => c.name)]), [["Shape", ["Circle", "Square", "area"]], ["circle", []]]);
    assert.equal(outline[0].range.end.line, 13);
  },

  async "the types of variables"() {
    const document = await open("main.ax");
    const all = new vscode.Range(0, 0, document.lineCount, 0);
    const hints = await ask("executeInlayHintProvider", document.uri, all);
    assert.deepEqual(hints.map((h) => h.label), [": float", ": shapes.Shape", ": List[shapes.Shape]", ": str"]);
    const line = document.lineAt(hints[3].position.line).text;
    assert.equal(line.slice(0, hints[3].position.character), "    let text");
    await vscode.workspace.getConfiguration("axiom").update("typeHints", false, vscode.ConfigurationTarget.Global);
    assert.deepEqual(await ask("executeInlayHintProvider", document.uri, all), []);
    await vscode.workspace.getConfiguration("axiom").update("typeHints", undefined, vscode.ConfigurationTarget.Global);
  },

  async "messages and their fixes"() {
    const document = await open("wrong.ax");
    const problems = await until("the messages", () => problemsOf(document).length > 0 && problemsOf(document));
    assert.deepEqual(problems.map((p) => [p.code, document.getText(p.range)]), [["unknown-name", "nme"], ["unknown-name", "nam"], ["type-mismatch", "user.name.len()"]]);
    assert.match(problems[1].message, /has no field `nam`\nFix: replace with `name`$/);
    const [fix] = await ask("executeCodeActionProvider", document.uri, problems[1].range, vscode.CodeActionKind.QuickFix.value);
    assert.equal(fix.title, "Replace with `name`");
    await vscode.workspace.applyEdit(fix.edit);
    assert.equal(document.lineAt(6).text, '    print("😀 {user.name}")');
    await until("one message less", () => problemsOf(document).length === 2);
    const [all] = await ask("executeCodeActionProvider", document.uri, new vscode.Range(0, 0, 0, 0), vscode.CodeActionKind.SourceFixAll.value);
    await vscode.workspace.applyEdit(all.edit);
    await until("no messages", () => problemsOf(document).length === 0);
    assert.equal(document.lineAt(7).text, '    print("{user.name.len()}")');
    await vscode.commands.executeCommand("workbench.action.files.revert");
  },

  async "a module's mistakes are shown while only the program is open"() {
    await vscode.commands.executeCommand("workbench.action.closeAllEditors");
    const file = path.join(folder(), "shapes.ax");
    const right = fs.readFileSync(file, "utf8");
    const document = await open("main.ax");
    const uri = vscode.Uri.file(file);
    // Another program writes the file, as agents do.
    fs.writeFileSync(file, right.replace("side * side", "side * sid"));
    const [problem] = await until("the message about the module", () => vscode.languages.getDiagnostics(uri).length > 0 && vscode.languages.getDiagnostics(uri));
    assert.equal(problem.range.start.line, 10);
    fs.writeFileSync(file, right);
    await until("no message", () => vscode.languages.getDiagnostics(uri).length === 0);
    assert.deepEqual(problemsOf(document), []);
  },

  async "suggestions"() {
    const users = "struct User {\n    name: str\n    age: int\n\n    fn greet(self, other: str) {\n    }\n}\n\n";
    const members = await fitting(`${users}fn main() {\n    let user = User(name: "😀", age: 3)\n    if "😀" == user.|\n}\n`);
    assert.deepEqual(members.map((i) => i.label).sort(), ["age", "clone", "greet", "name"]);
    assert.equal(members.find((i) => i.label === "greet").insertText.value, "greet($0)");
    assert.equal(members.find((i) => i.label === "clone").insertText.value, "clone()");
    assert.deepEqual((await fitting(`${users}fn main() {\n    let user = User(|)\n}\n`)).map((i) => i.label).sort(), ["age: ", "name: "]);
    const scope = await fitting("fn main() {\n    let counter = 1\n    cou|\n}\n");
    assert.ok(scope.some((i) => i.label === "counter") && scope.some((i) => i.label === "while") && scope.some((i) => i.label === "print"));
    assert.deepEqual((await fitting("use std.|\n\nfn main() {\n}\n")).map((i) => i.label).sort(), ["bytes", "canvas", "env", "fs", "http", "io", "json", "net", "process", "random", "thread", "time", "ui", "unicode"]);
    assert.deepEqual(await fitting("// note|\nfn main() {\n}\n"), []);
  },

  async "a file that was never saved"() {
    const [document] = await write("fn double(x: int) -> int {\n    return x * y\n}\n|");
    const [problem] = await until("the message", () => problemsOf(document).length > 0 && problemsOf(document));
    assert.match(problem.message, /there is no `y` here/);
  },

  async "renaming across files"() {
    const document = await open("main.ax");
    const edit = await ask("executeDocumentRenameProvider", document.uri, at(document, "area"), "surface");
    assert.deepEqual(edit.entries().map(([uri, edits]) => [path.basename(uri.path), edits.length]).sort(), [["main.ax", 1], ["shapes.ax", 1]]);
    await vscode.workspace.applyEdit(edit);
    // Nothing is saved yet: the compiler gets both files from the editor.
    assert.match(fs.readFileSync(path.join(folder(), "shapes.ax"), "utf8"), /fn area/);
    await until("no messages", async () => /fn surface\(self\)/.test(await explained(document, at(document, "surface"))));
    assert.deepEqual(problemsOf(document), []);
    await assert.rejects(ask("executeDocumentRenameProvider", document.uri, at(document, "fixed"), "other"));
    await Promise.all(vscode.workspace.textDocuments.filter((d) => d.isDirty && !d.isUntitled).map((d) => d.save()));
  },

  async "building and running"() {
    const ended = (command) =>
      new Promise((resolve) => {
        const listener = vscode.tasks.onDidEndTaskProcess((event) => {
          if (event.execution.task.definition.command === command) {
            listener.dispose();
            resolve(event.exitCode);
          }
        });
      });
    // From the module: the program is the main.ax above it.
    await open(path.join("figures", "square.ax"));
    const built = ended("build");
    await vscode.commands.executeCommand("axiom.build");
    assert.equal(await built, 0);
    assert.ok(fs.existsSync(path.join(folder(), "build", "main.exe")));
    await open("main.ax");
    const ran = ended("run");
    await vscode.commands.executeCommand("axiom.run");
    assert.equal(await ran, 0);
  },
};

async function run() {
  await vscode.extensions.getExtension("jynxzio5.axiom").activate();
  const results = [];
  for (const [name, test] of Object.entries(TESTS).filter(([name]) => name.includes(process.env.AXIOM_ONLY ?? ""))) {
    const start = Date.now();
    try {
      await test();
      results.push(`ok      ${name} (${Date.now() - start} ms)`);
    } catch (error) {
      results.push(`WRONG   ${name}\n${error.stack}`);
    }
  }
  const wrong = results.filter((r) => r.startsWith("WRONG")).length;
  results.push(wrong ? `${wrong} of ${results.length} went wrong` : `${results.length} tests, all fine`);
  fs.writeFileSync(process.env.AXIOM_RESULT, `${results.join("\n")}\n`);
  if (wrong) {
    throw new Error(`${wrong} went wrong`);
  }
}

module.exports = { run };
