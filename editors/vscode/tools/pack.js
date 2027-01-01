// Packs the extension into build/axiom-<version>.vsix, which is a zip archive with a description in front.
//
//     node tools/pack.js

const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");

const ROOT = path.join(__dirname, "..");
const PARTS = ["package.json", "README.md", "icons", "source", "syntaxes"];
const TYPES = { ".js": "application/javascript", ".json": "application/json", ".md": "text/markdown", ".png": "image/png", ".svg": "image/svg+xml", ".vsixmanifest": "text/xml" };

function filesIn(part) {
  const full = path.join(ROOT, part);
  return fs.statSync(full).isDirectory() ? fs.readdirSync(full).sort().flatMap((name) => filesIn(`${part}/${name}`)) : [part];
}

function escaped(text) {
  return text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

function description(extension) {
  return `<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="${extension.name}" Version="${extension.version}" Publisher="${extension.publisher}" />
    <DisplayName>${escaped(extension.displayName)}</DisplayName>
    <Description xml:space="preserve">${escaped(extension.description)}</Description>
    <Categories>${escaped(extension.categories.join(","))}</Categories>
    <GalleryFlags>Public</GalleryFlags>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="${escaped(extension.engines.vscode)}" />
      <Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace" />
      <Property Id="Microsoft.VisualStudio.Services.Links.Source" Value="${escaped(extension.repository.url)}" />
    </Properties>
    <Icon>extension/${extension.icon}</Icon>
  </Metadata>
  <Installation>
    <InstallationTarget Id="Microsoft.VisualStudio.Code" />
  </Installation>
  <Dependencies />
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true" />
    <Asset Type="Microsoft.VisualStudio.Services.Icons.Default" Path="extension/${extension.icon}" Addressable="true" />
  </Assets>
</PackageManifest>
`;
}

function contentTypes() {
  const types = Object.entries(TYPES).map(([ending, type]) => `<Default Extension="${ending}" ContentType="${type}"/>`);
  return `<?xml version="1.0" encoding="utf-8"?>\n<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">${types.join("")}</Types>\n`;
}

// A zip archive of `[name, content]` pairs. All dates are the same, so the same files always give the same archive.
function zip(entries) {
  const VERSION = 20;
  const UTF8 = 0x0800;
  const DEFLATE = 8;
  const DATE = (2027 - 1980) << 9 | 1 << 5 | 1;
  const files = [];
  const directory = [];
  let at = 0;
  for (const [name, content] of entries) {
    const title = Buffer.from(name);
    const packed = zlib.deflateRawSync(content, { level: 9 });
    const common = Buffer.alloc(26);
    common.writeUInt16LE(VERSION, 0);
    common.writeUInt16LE(UTF8, 2);
    common.writeUInt16LE(DEFLATE, 4);
    common.writeUInt16LE(DATE, 8);
    common.writeUInt32LE(zlib.crc32(content), 10);
    common.writeUInt32LE(packed.length, 14);
    common.writeUInt32LE(content.length, 18);
    common.writeUInt16LE(title.length, 22);
    const file = Buffer.concat([Buffer.from("PK\x03\x04"), common, title, packed]);
    const end = Buffer.alloc(14);
    end.writeUInt32LE(at, 10);
    directory.push(Buffer.concat([Buffer.from("PK\x01\x02"), Buffer.from([VERSION, 0]), common, end, title]));
    files.push(file);
    at += file.length;
  }
  const list = Buffer.concat(directory);
  const last = Buffer.alloc(22);
  last.write("PK\x05\x06", "latin1");
  last.writeUInt16LE(entries.length, 8);
  last.writeUInt16LE(entries.length, 10);
  last.writeUInt32LE(list.length, 12);
  last.writeUInt32LE(at, 16);
  return Buffer.concat([...files, list, last]);
}

function pack(folder = path.join(ROOT, "build")) {
  const extension = JSON.parse(fs.readFileSync(path.join(ROOT, "package.json"), "utf8"));
  const entries = [
    ["extension.vsixmanifest", Buffer.from(description(extension))],
    ["[Content_Types].xml", Buffer.from(contentTypes())],
    ...PARTS.flatMap(filesIn).map((file) => [`extension/${file}`, fs.readFileSync(path.join(ROOT, file))]),
  ];
  const output = path.join(folder, `${extension.name}-${extension.version}.vsix`);
  fs.mkdirSync(folder, { recursive: true });
  fs.writeFileSync(output, zip(entries));
  return output;
}

if (require.main === module) {
  const output = pack();
  console.log(`${output}, ${Math.ceil(fs.statSync(output).size / 1024)} KB`);
}

module.exports = { pack };
