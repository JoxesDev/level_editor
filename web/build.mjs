// Builds the editor for the browser into web/dist.
//
//   node web/build.mjs           release build
//   node web/build.mjs --fast    quicker to build, larger and slower to run
//
// Works on Windows and on Vercel's Linux machines, where it installs Rust.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";

const web = path.dirname(fileURLToPath(import.meta.url));
const root = path.dirname(web);
const target = path.join(root, "target", "web");
const dist = path.join(web, "dist");
const windows = process.platform === "win32";
const exe = windows ? ".exe" : "";
const profile = process.argv.includes("--fast") ? "release" : "web";
const TRIPLE = "wasm32-unknown-unknown";

const env = { ...process.env, CARGO_TARGET_DIR: target };
const cargoBin = path.join(process.env.CARGO_HOME ?? path.join(os.homedir(), ".cargo"), "bin");
env.PATH = [cargoBin, process.env.PATH ?? process.env.Path].join(path.delimiter);
delete env.Path;
// rust-toolchain.toml names the Windows toolchain of the desktop editor.
if (!windows) env.RUSTUP_TOOLCHAIN = "stable";

function run(command, args, options = {}) {
  console.log(`> ${path.basename(command)} ${args.join(" ")}`);
  return execFileSync(command, args, { cwd: root, env, stdio: "inherit", ...options });
}

function installed(command) {
  try {
    execFileSync(command, ["--version"], { cwd: root, env, stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

if (!installed("rustup")) {
  if (!process.env.CI && !process.env.VERCEL) {
    throw new Error("Falta Rust. Instálalo desde https://rustup.rs y repite la compilación.");
  }
  const script = "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal";
  run("sh", ["-c", script]);
}
run("rustup", ["target", "add", TRIPLE]);

if (windows) {
  // The desktop linker script does not serve the build tools used here.
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], { cwd: root, env })
    .toString()
    .trim();
  env.CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = path.join(
    sysroot,
    "lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/x86_64-w64-mingw32-gcc.exe",
  );
}

// The generator must match the library version exactly.
const lock = fs.readFileSync(path.join(root, "Cargo.lock"), "utf8");
const version = lock.match(/name = "wasm-bindgen"\r?\nversion = "([^"]+)"/)[1];
const tools = path.join(target, `wasm-bindgen-${version}`);
const generator = path.join(tools, "bin", `wasm-bindgen${exe}`);
if (!fs.existsSync(generator)) {
  run("cargo", ["install", "wasm-bindgen-cli", "--version", version, "--locked", "--root", tools]);
}

run("cargo", [
  "build", "--locked", "-p", "editor_app", "--bin", "level_editor",
  "--target", TRIPLE, "--profile", profile,
]);

fs.rmSync(dist, { recursive: true, force: true });
fs.mkdirSync(dist, { recursive: true });
run(generator, [
  path.join(target, TRIPLE, profile, "level_editor.wasm"),
  "--target", "web", "--no-typescript", "--out-dir", path.join(dist, "pkg"),
]);

const SOURCES = ["build.mjs", "serve.mjs", "dist", "test", "sw.js"];
for (const name of fs.readdirSync(web)) {
  if (!SOURCES.includes(name)) {
    fs.cpSync(path.join(web, name), path.join(dist, name), { recursive: true });
  }
}

// The service worker needs the list of files and a name for this version.
const files = fs
  .readdirSync(dist, { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => path.relative(dist, path.join(entry.parentPath, entry.name)))
  .map((name) => name.split(path.sep).join("/"))
  .sort();
const hash = createHash("sha256");
const worker = fs.readFileSync(path.join(web, "sw.js"), "utf8");
for (const name of files) hash.update(name).update(fs.readFileSync(path.join(dist, name)));
const release = hash.update(worker).digest("hex").slice(0, 16);
fs.writeFileSync(
  path.join(dist, "sw.js"),
  worker.replace("__VERSION__", release).replace("__FILES__", JSON.stringify(files)),
);
const updates = path.join(dist, "updates.js");
fs.writeFileSync(updates, fs.readFileSync(updates, "utf8").replace("__VERSION__", release));

const size = fs.statSync(path.join(dist, "pkg", "level_editor_bg.wasm")).size;
console.log(`web/dist listo: ${(size / 1024 / 1024).toFixed(1)} MB de programa.`);
