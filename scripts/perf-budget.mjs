import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";

const dist = "web/dist/assets";
const budgets = {
  initial: 32 * 1024,
  editor: 200 * 1024,
  nextEditor: 12 * 1024,
  css: 8 * 1024,
  binary: 6 * 1024 * 1024,
};

function gz(file) {
  return zlib.gzipSync(fs.readFileSync(path.join(dist, file))).length;
}

const files = fs.readdirSync(dist);
const initial = files.find((f) => /^index-.*\.js$/.test(f));
const editor = files.find((f) => /^Editor-.*\.js$/.test(f));
const nextEditor = files.find((f) => /^NextEditor-.*\.js$/.test(f));
const css = files.find((f) => /^index-.*\.css$/.test(f));

if (!initial || !editor || !nextEditor || !css) {
  console.error("perf-budget: built assets not found; run `npm run build` in web/ first");
  process.exit(1);
}

const rows = [
  ["initial js", gz(initial), budgets.initial],
  ["editor js", gz(editor), budgets.editor],
  ["next editor", gz(nextEditor), budgets.nextEditor],
  ["css", gz(css), budgets.css],
];

const binaryPath =
  process.argv[2] ||
  (fs.existsSync("target/release/nonote")
    ? "target/release/nonote"
    : "target/x86_64-pc-windows-gnu/release/nonote.exe");
if (fs.existsSync(binaryPath)) {
  rows.push(["binary", fs.statSync(binaryPath).size, budgets.binary]);
}

let failed = false;
for (const [name, size, limit] of rows) {
  const ok = size <= limit;
  if (!ok) failed = true;
  console.log(
    `${ok ? "ok  " : "FAIL"} ${name.padEnd(11)} ${(size / 1024).toFixed(1).padStart(8)} KB  budget ${(limit / 1024).toFixed(0)} KB`
  );
}

process.exit(failed ? 1 : 0);
