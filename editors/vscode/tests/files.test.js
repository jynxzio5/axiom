// Checks the files of the extension without an editor:
//
//     node --test tests/*.test.js

const assert = require("node:assert");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const zlib = require("node:zlib");
const { pack } = require("../tools/pack");

const ROOT = path.join(__dirname, "..");
const AXIOM = path.join(ROOT, "../..");

const read = (file) => fs.readFileSync(path.join(ROOT, file), "utf8").replaceAll("\r\n", "\n");
const extension = JSON.parse(read("package.json"));
const grammar = JSON.parse(read("syntaxes/axiom.tmLanguage.json"));
const code = fs.readdirSync(path.join(ROOT, "source")).map((file) => read(`source/${file}`)).join("\n");

// Every rule of the colours, also those inside others.
function rules(from = grammar) {
  const inside = [...(from.patterns ?? []), ...Object.values(from.repository ?? {})];
  return [from, ...inside.flatMap((rule) => rules(rule))];
}

// What the file says inside of `name(a|b|c)`.
function words(name) {
  const found = rules().filter((rule) => rule.name === name && rule.match).flatMap((rule) => [...rule.match.matchAll(/\(((?:\w+\|)+\w+)\)/g)]);
  return found.flatMap(([, list]) => list.split("|"));
}

test("the colours know exactly the keywords of the compiler", () => {
  const tokens = fs.readFileSync(path.join(AXIOM, "compiler/crates/axiom_lexer/src/token.rs"), "utf8");
  const list = /words \{([^{}]*)\}\s*signs \{/.exec(tokens.slice(tokens.indexOf("tokens! {")))[1];
  const expected = [...list.matchAll(/"(\w+)"/g)].map(([, word]) => word);
  const names = ["keyword.control.axiom", "keyword.operator.wordlike.axiom", "storage.type.axiom", "storage.modifier.axiom", "constant.language.axiom"];
  // `none` is an ordinary name for the compiler.
  const found = names.flatMap(words).filter((word) => word !== "none");
  assert.ok(expected.length > 25, `only ${expected.length} keywords`);
  assert.deepStrictEqual(found.sort(), expected.sort());
});

test("the colours know the simple types of the library", () => {
  const prelude = fs.readFileSync(path.join(AXIOM, "std/prelude.ax"), "utf8");
  const builtin = [...prelude.matchAll(/^(?:pub )?builtin ([a-z]\w*)/gm)].map(([, name]) => name);
  const known = words("support.type.primitive.axiom");
  assert.ok(known.includes("int"));
  assert.deepStrictEqual(builtin.filter((name) => name !== "fn" && !known.includes(name)), []);
});

test("every rule of the colours can be used", () => {
  for (const rule of rules()) {
    for (const pattern of [rule.match, rule.begin, rule.end].filter(Boolean)) {
      assert.doesNotThrow(() => new RegExp(pattern, "u"), pattern);
    }
    if (rule.include?.startsWith("#")) {
      assert.ok(grammar.repository[rule.include.slice(1)], `${rule.include} doesn't exist`);
    }
  }
  const language = JSON.parse(read("syntaxes/language.json"));
  for (const pattern of Object.values(language.indentationRules)) {
    assert.doesNotThrow(() => new RegExp(pattern), pattern);
  }
  assert.deepStrictEqual("let größe_2 = a.b".match(new RegExp(language.wordPattern.pattern, "gu")), ["let", "größe_2", "a", "b"]);
});

test("everything that package.json names is there", () => {
  const { commands, menus, languages, grammars, configuration } = extension.contributes;
  const files = [extension.main, extension.icon, ...grammars.map((g) => g.path), ...languages.flatMap((l) => [l.configuration, l.icon.light, l.icon.dark])];
  files.forEach((file) => assert.ok(fs.existsSync(path.join(ROOT, file)), file));
  const names = commands.map((command) => command.command);
  names.forEach((name) => assert.ok(code.includes(`"${name}"`), `nothing does ${name}`));
  Object.values(menus).flat().forEach((entry) => assert.ok(names.includes(entry.command), `${entry.command} is no command`));
  for (const setting of Object.keys(configuration.properties)) {
    assert.ok(code.includes(`"${setting.split(".")[1]}"`), `nothing reads ${setting}`);
  }
});

test("the logo is the same as the one of the project", () => {
  const logos = fs.readdirSync(path.join(AXIOM, "assets"), { recursive: true }).filter((file) => file.endsWith(".svg"));
  const own = read("icons/axiom.svg").trim();
  assert.ok(logos.some((file) => fs.readFileSync(path.join(AXIOM, "assets", file), "utf8").replaceAll("\r\n", "\n").trim() === own));
});

// Reads the archive the way others do: from the list at its end.
function unpack(archive) {
  const end = archive.lastIndexOf("PK\x05\x06", undefined, "latin1");
  const files = new Map();
  let at = archive.readUInt32LE(end + 16);
  for (let left = archive.readUInt16LE(end + 10); left > 0; left -= 1) {
    assert.strictEqual(archive.readUInt32LE(at), 0x02014b50);
    const [packed, size, name] = [archive.readUInt32LE(at + 20), archive.readUInt32LE(at + 24), archive.readUInt16LE(at + 28)];
    const start = archive.readUInt32LE(at + 42);
    const content = start + 30 + archive.readUInt16LE(start + 26) + archive.readUInt16LE(start + 28);
    const raw = archive.subarray(content, content + packed);
    const file = archive.readUInt16LE(at + 10) === 8 ? zlib.inflateRawSync(raw) : raw;
    assert.strictEqual(file.length, size);
    assert.strictEqual(zlib.crc32(file), archive.readUInt32LE(at + 16));
    files.set(archive.toString("utf8", at + 46, at + 46 + name), file);
    at += 46 + name + archive.readUInt16LE(at + 30) + archive.readUInt16LE(at + 32);
  }
  return files;
}

test("the packed extension has every file and nothing else", () => {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "axiom-pack-"));
  try {
    const files = unpack(fs.readFileSync(pack(folder)));
    const expected = ["package.json", "README.md", ...["icons", "source", "syntaxes"].flatMap((part) => fs.readdirSync(path.join(ROOT, part)).map((file) => `${part}/${file}`))];
    assert.deepStrictEqual([...files.keys()].sort(), ["extension.vsixmanifest", "[Content_Types].xml", ...expected.map((file) => `extension/${file}`)].sort());
    expected.forEach((file) => assert.ok(files.get(`extension/${file}`).equals(fs.readFileSync(path.join(ROOT, file))), file));
    const manifest = files.get("extension.vsixmanifest").toString();
    assert.ok(manifest.includes(`Version="${extension.version}"`) && manifest.includes(`Publisher="${extension.publisher}"`));
  } finally {
    fs.rmSync(folder, { recursive: true });
  }
});
