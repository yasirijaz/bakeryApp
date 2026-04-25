import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const root = join(__dirname, "..");
const pkg = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
const v = String(pkg.version ?? "").trim();
if (!/^\d+\.\d+\.\d+/.test(v)) {
  throw new Error(`Invalid package.json version: ${v}`);
}

const cargoPath = join(root, "src-tauri", "Cargo.toml");
let cargo = readFileSync(cargoPath, "utf8");
const cargoRe = /^version\s*=\s*"[^"]*"/m;
if (!cargoRe.test(cargo)) {
  throw new Error("Could not find [package] version in src-tauri/Cargo.toml");
}
cargo = cargo.replace(cargoRe, `version = "${v}"`);
writeFileSync(cargoPath, cargo, "utf8");

const tauriPath = join(root, "src-tauri", "tauri.conf.json");
const tauri = JSON.parse(readFileSync(tauriPath, "utf8"));
tauri.version = v;
writeFileSync(tauriPath, JSON.stringify(tauri, null, 2) + "\n", "utf8");

console.log(`Synced version to ${v}`);
