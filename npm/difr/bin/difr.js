#!/usr/bin/env node
"use strict";

const { spawnSync } = require("node:child_process");

const target = `${process.platform}-${process.arch}`;
const executable = process.platform === "win32" ? "difr.exe" : "difr";

let binary;
try {
  binary = require.resolve(`@difr/${target}/${executable}`);
} catch {
  console.error(
    `difr: no program found for ${target}. If this platform is supported, ` +
      "reinstall without --omit=optional.",
  );
  process.exit(2);
}

const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`difr: ${result.error.message}`);
  process.exit(2);
}
if (result.signal) {
  process.kill(process.pid, result.signal);
}
process.exit(result.status ?? 2);
