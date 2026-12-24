# Contributing

Bug reports are most useful with a pair of small files that show the problem.
Please remove anything private from them first.

Before opening a pull request, run what CI runs:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Layout

- `crates/difr-core` reads files and compares them. It never prints.
- `crates/difr` is the command: arguments, terminal output and Git.
- `npm` and `nuget` wrap the prebuilt command in packages.

## Adding a format

1. Add it to `Format` in `detect.rs`.
2. Add a module in `formats/` that returns an existing `Diff` variant if one
   fits. New variants also need rendering in `crates/difr/src/render.rs`.
3. Add end-to-end tests in `crates/difr/tests/compare.rs`. Build the files in
   the test where possible instead of committing binaries.

When a file can't be read properly, return an error. Reporting "no differences"
for something difr didn't understand is the worst bug it can have.

## Releasing

1. Update the version in `Cargo.toml`, in both `[workspace.package]` and the
   `difr-core` dependency, and add the changes to `CHANGELOG.md`.
2. Tag the commit `v<version>` and push the tag. The release workflow builds
   every platform and publishes to npm and NuGet. npm uses the `NPM_TOKEN`
   secret. NuGet uses trusted publishing, which is tied to the repository and
   the name of `release.yml`.
