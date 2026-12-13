// GPUI i18n check: every t/t_or/t_fmt key used in product code
// (src/app, src/ui, src/sys, src/macos) must exist in all 16 shipped
// locale files (../src/i18n/locales/*.json, shared with the Tauri app).
// The dev gallery (src/gallery, feature-gated) is excluded.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(import.meta.url), "..", ".."); // gpui-app/
const localesDir = join(root, "..", "src", "i18n", "locales");
const scanDirs = ["src/app", "src/ui", "src/sys", "src/macos"];

function* walk(dir) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) yield* walk(p);
    else if (p.endsWith(".rs")) yield p;
  }
}

function flatten(obj, prefix = "", out = {}) {
  for (const [k, v] of Object.entries(obj)) {
    const key = prefix ? `${prefix}.${k}` : k;
    if (v && typeof v === "object") flatten(v, key, out);
    else out[key] = v;
  }
  return out;
}

const used = new Map(); // key -> [files]
const keyRe = /\b(?:t_or|t_fmt|t)\(\s*"([^"]+)"/g;
for (const dir of scanDirs) {
  for (const file of walk(join(root, dir))) {
    const text = readFileSync(file, "utf8");
    for (const m of text.matchAll(keyRe)) {
      const key = m[1];
      if (!used.has(key)) used.set(key, []);
      used.get(key).push(relative(root, file));
    }
  }
}

let failed = false;
for (const name of readdirSync(localesDir).filter((f) => f.endsWith(".json")).sort()) {
  const locale = flatten(JSON.parse(readFileSync(join(localesDir, name), "utf8")));
  const missing = [...used.keys()].filter((k) => !(k in locale));
  if (missing.length > 0) {
    failed = true;
    console.error(`${name}: missing ${missing.length} key(s)`);
    for (const k of missing) {
      console.error(`  ${k}  (used in ${[...new Set(used.get(k))].join(", ")})`);
    }
  }
}

if (failed) {
  console.error("\ni18n check FAILED — add the missing keys to every locale in ../src/i18n/locales/.");
  process.exit(1);
}
console.log(`i18n check passed: ${used.size} GPUI keys present in all locales.`);
