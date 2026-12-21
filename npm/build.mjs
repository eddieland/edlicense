#!/usr/bin/env node
// Lays out the npm packages for a release, ready for `npm pack` or `npm publish`:
//
//   node npm/build.mjs <binaries-dir> <out-dir>
//
// <binaries-dir> holds the release binaries under their GitHub release names, such as `edlicense-macos-aarch64`.
// <out-dir> gets one directory per package: one per platform, holding only its binary, and `edlicense`, which holds
// the launcher in npm/edlicense and depends on every platform package at the same version. The version is the one in
// Cargo.toml. Needs no dependencies.
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Each npm platform package and the release binary it carries. `os` and `cpu` use Node's names, which the launcher
// reads from `process.platform` and `process.arch`. The Linux binaries are linked statically against musl, so they
// run on glibc and musl distributions alike. A package is called `edlicense-<os>-<cpu>` unless `name` says otherwise:
// npm's spam filter refuses `edlicense-win32-x64`, so that one is under the maintainer's scope. The launcher has the
// same exception.
const PLATFORMS = [
  { os: "linux", cpu: "x64", binary: "edlicense-linux-x86_64-musl" },
  { os: "linux", cpu: "arm64", binary: "edlicense-linux-aarch64-musl" },
  { os: "darwin", cpu: "x64", binary: "edlicense-macos-x86_64" },
  { os: "darwin", cpu: "arm64", binary: "edlicense-macos-aarch64" },
  { os: "win32", cpu: "x64", binary: "edlicense-windows-x86_64.exe", name: "@eddieland/edlicense-win32-x64" },
];

const [binariesDir, outDir] = process.argv.slice(2);
if (!binariesDir || !outDir) {
  console.error("usage: node npm/build.mjs <binaries-dir> <out-dir>");
  process.exit(2);
}

const npmDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.dirname(npmDir);

const cargoToml = readFileSync(path.join(repoRoot, "Cargo.toml"), "utf8");
const version = cargoToml.match(/^version = "([^"]+)"$/m)?.[1];
if (!version) {
  console.error("could not find the package version in Cargo.toml");
  process.exit(1);
}

const main = JSON.parse(readFileSync(path.join(npmDir, "edlicense", "package.json"), "utf8"));

function writePackage(dir, manifest) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(path.join(dir, "bin"), { recursive: true });
  writeFileSync(path.join(dir, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  copyFileSync(path.join(repoRoot, "LICENSE"), path.join(dir, "LICENSE"));
}

const optionalDependencies = {};
for (const { os, cpu, binary, name = `edlicense-${os}-${cpu}` } of PLATFORMS) {
  const source = path.join(binariesDir, binary);
  if (!existsSync(source)) {
    console.error(`missing ${source}, the binary for ${name}`);
    process.exit(1);
  }

  const dir = path.join(outDir, `edlicense-${os}-${cpu}`);
  writePackage(dir, {
    name,
    version,
    description: `The ${os}-${cpu} binary of edlicense. Install the \`edlicense\` package, which uses it.`,
    license: main.license,
    homepage: main.homepage,
    bugs: main.bugs,
    repository: main.repository,
    os: [os],
    cpu: [cpu],
    files: ["bin/"],
  });
  const target = path.join(dir, "bin", os === "win32" ? "edlicense.exe" : "edlicense");
  copyFileSync(source, target);
  chmodSync(target, 0o755);
  writeFileSync(path.join(dir, "README.md"), `# ${name}\n\nThe ${os}-${cpu} binary of [edlicense](${main.homepage}). Install \`edlicense\`, not this package.\n`);

  optionalDependencies[name] = version;
}

const mainDir = path.join(outDir, main.name);
writePackage(mainDir, { ...main, version, optionalDependencies });
copyFileSync(path.join(npmDir, "edlicense", "bin", "edlicense.js"), path.join(mainDir, "bin", "edlicense.js"));
chmodSync(path.join(mainDir, "bin", "edlicense.js"), 0o755);
copyFileSync(path.join(repoRoot, "README.md"), path.join(mainDir, "README.md"));

console.log(`Laid out edlicense ${version} for npm in ${outDir}:`);
for (const name of [...Object.keys(optionalDependencies), main.name]) {
  console.log(`  ${name}`);
}
