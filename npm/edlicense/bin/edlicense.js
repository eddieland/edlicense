#!/usr/bin/env node
// Runs the edlicense binary for this platform. The binary comes in a separate package per platform, such as
// `edlicense-linux-x64`, which this package lists in `optionalDependencies`: npm installs only the one whose `os` and
// `cpu` match, so each install downloads a single binary and runs no install script.
"use strict";

const { spawnSync } = require("node:child_process");
const path = require("node:path");

// npm refuses the name `edlicense-win32-x64`, so the Windows package has a scope. npm/build.mjs names it the same way.
const scope = process.platform === "win32" ? "@eddieland/" : "";
const platformPackage = `${scope}edlicense-${process.platform}-${process.arch}`;
const executable = process.platform === "win32" ? "edlicense.exe" : "edlicense";

let binary;
try {
  binary = path.join(path.dirname(require.resolve(`${platformPackage}/package.json`)), "bin", executable);
} catch {
  console.error(
    `edlicense: there is no prebuilt binary for ${process.platform}-${process.arch}, or npm skipped installing ` +
      `${platformPackage}. Reinstall without --omit=optional or --no-optional, or install edlicense another way: ` +
      "https://github.com/eddieland/edlicense#installation",
  );
  process.exit(1);
}

const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit", windowsHide: true });
if (result.error) {
  console.error(`edlicense: could not run ${binary}: ${result.error.message}`);
  process.exit(1);
}
if (result.signal) {
  // End the same way the binary did, so a shell sees the signal rather than a plain exit status.
  process.kill(process.pid, result.signal);
}
process.exit(result.status ?? 1);
