// A build on a newer Unicode version may elide quotes on a key older
// Android WebViews or Safari cannot parse. Check every emitted module,
// including lazy dictionaries. Strings and data are deliberately untouched.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import ts from "typescript";

export function verifyCode(text, fileName = "chunk.js") {
  const source = ts.createSourceFile(fileName, text, ts.ScriptTarget.Latest, false, ts.ScriptKind.JS);
  if (source.parseDiagnostics.length) throw new Error(fileName + " contains invalid JavaScript");
  function walk(node) {
    if (ts.isIdentifier(node) && /[^\x00-\x7f]/u.test(node.text) && !ts.isIdentifierText(node.text, ts.ScriptTarget.ES5)) {
      const pos = source.getLineAndCharacterOfPosition(node.getStart(source));
      throw new Error(fileName + " " + (pos.line + 1) + ":" + (pos.character + 1) +
        " — keep Unicode-dependent data keys quoted for system WebViews. Check Vite's JSON configuration.");
    }
    ts.forEachChild(node, walk);
  }
  walk(source);
}

export function verifyFolder(folder) {
  const files = readdirSync(folder, { recursive: true }).filter(p => p.endsWith(".js"));
  if (!files.length) throw new Error("No application scripts to check");
  for (const path of files) verifyCode(readFileSync(join(folder, path), "utf8"), path);
  return files.length;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const count = verifyFolder(process.argv[2] ?? "dist");
  console.log("Verified WebView identifiers in " + count + " modules");
}
