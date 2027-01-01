// Opens a real editor with settings of its own, in which `suite.js` tries the whole extension.
//
//     node tests/editor/start.js

const { spawn } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const ROOT = path.join(__dirname, "..", "..");
const PROGRAMS = process.env.LOCALAPPDATA ? path.join(process.env.LOCALAPPDATA, "Programs") : "";
const EDITORS = [process.env.AXIOM_EDITOR, path.join(PROGRAMS, "Microsoft VS Code", "Code.exe"), "C:\\Program Files\\Microsoft VS Code\\Code.exe", path.join(PROGRAMS, "cursor", "Cursor.exe")];

const editor = EDITORS.find((file) => file && fs.existsSync(file));
const target = path.join(ROOT, "..", "..", "compiler", "target");
const compiler = [process.env.AXIOM_COMPILER, path.join(target, "release", "axiom.exe"), path.join(target, "debug", "axiom.exe")].find((file) => file && fs.existsSync(file));
if (!editor || !compiler) {
  console.error(editor ? "The compiler isn't built yet: cargo build --release" : "No editor was found; name one in AXIOM_EDITOR.");
  process.exit(2);
}

const folder = fs.mkdtempSync(path.join(os.tmpdir(), "axiom-editor-"));
const work = path.join(folder, "work");
fs.cpSync(path.join(__dirname, "programs"), work, { recursive: true });
const user = path.join(folder, "user", "User");
fs.mkdirSync(user, { recursive: true });
const settings = { "axiom.path": compiler, "security.workspace.trust.enabled": false, "telemetry.telemetryLevel": "off", "update.mode": "none", "workbench.startupEditor": "none" };
fs.writeFileSync(path.join(user, "settings.json"), JSON.stringify(settings));

const args = [
  work,
  `--extensionDevelopmentPath=${ROOT}`,
  `--extensionTestsPath=${path.join(__dirname, "suite.js")}`,
  `--user-data-dir=${path.join(folder, "user")}`,
  `--extensions-dir=${path.join(folder, "extensions")}`,
  "--disable-extensions",
  "--skip-welcome",
  "--skip-release-notes",
  ...process.argv.slice(2),
];
const environment = { ...process.env, AXIOM_RESULT: path.join(folder, "result.txt") };
// Set when this is started from a terminal inside an editor; the new one would only be a helper process then.
delete environment.ELECTRON_RUN_AS_NODE;
spawn(editor, args, { env: environment, stdio: "ignore" }).on("exit", (code) => {
  const result = fs.existsSync(environment.AXIOM_RESULT) ? fs.readFileSync(environment.AXIOM_RESULT, "utf8") : "The editor ended before the tests did.\n";
  process.stdout.write(result);
  fs.rmSync(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  process.exit(code || !result.endsWith("fine\n") ? 1 : 0);
});
