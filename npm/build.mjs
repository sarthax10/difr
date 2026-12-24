// Usage: node npm/build.mjs <binaries> [target...]
//
// Turns <binaries>/<target>/difr[.exe] into publishable packages in npm/dist.
// Builds every target unless some are named.

import { chmodSync, cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const TARGETS = [
  "darwin-arm64",
  "darwin-x64",
  "linux-arm64",
  "linux-x64",
  "win32-arm64",
  "win32-x64",
];

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const dist = join(here, "dist");

const [binaries, ...requested] = process.argv.slice(2);
const unknown = requested.filter((target) => !TARGETS.includes(target));
if (!binaries || unknown.length > 0) {
  console.error(`usage: node npm/build.mjs <binaries> [${TARGETS.join(" | ")}]...`);
  process.exit(1);
}

const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
const version = cargo.match(/^version = "(.+)"$/m)[1];
const main = JSON.parse(readFileSync(join(here, "difr", "package.json"), "utf8"));

function writePackage(directory, manifest) {
  writeFileSync(join(directory, "package.json"), JSON.stringify(manifest, null, 2) + "\n");
  for (const license of ["LICENSE-MIT", "LICENSE-APACHE"]) {
    cpSync(join(root, license), join(directory, license));
  }
  console.log(`${manifest.name}@${version}`);
}

rmSync(dist, { recursive: true, force: true });

for (const target of requested.length > 0 ? requested : TARGETS) {
  const [os, cpu] = target.split("-");
  const executable = os === "win32" ? "difr.exe" : "difr";
  const directory = join(dist, target);
  mkdirSync(directory, { recursive: true });
  cpSync(join(binaries, target, executable), join(directory, executable));
  chmodSync(join(directory, executable), 0o755);
  writeFileSync(
    join(directory, "README.md"),
    `The ${target} program for [difr](https://www.npmjs.com/package/@difr/cli).\n`,
  );
  writePackage(directory, {
    name: `@difr/${target}`,
    version,
    description: `The ${target} program for difr`,
    license: main.license,
    repository: main.repository,
    os: [os],
    cpu: [cpu],
    files: [executable, "LICENSE-*"],
    preferUnplugged: true,
  });
}

const directory = join(dist, "difr");
cpSync(join(here, "difr"), directory, { recursive: true });
cpSync(join(root, "README.md"), join(directory, "README.md"));
writePackage(directory, {
  ...main,
  version,
  files: ["bin", "LICENSE-*"],
  optionalDependencies: Object.fromEntries(TARGETS.map((target) => [`@difr/${target}`, version])),
});
