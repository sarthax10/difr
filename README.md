![difr](https://raw.githubusercontent.com/sarthax10/difr/main/assets/logo.svg)

[![CI](https://github.com/sarthax10/difr/actions/workflows/ci.yml/badge.svg)](https://github.com/sarthax10/difr/actions/workflows/ci.yml)
[![npm](https://img.shields.io/npm/v/@difr/cli)](https://www.npmjs.com/package/@difr/cli)
[![NuGet](https://img.shields.io/nuget/v/difr)](https://www.nuget.org/packages/difr)

`diff` for files that `diff` can't read. Give it two versions of a spreadsheet,
Word document or PDF and it prints what changed, in the terminal or in
`git diff`.

![difr comparing two spreadsheets and two Word documents](https://raw.githubusercontent.com/sarthax10/difr/main/assets/demo.svg)

## Install

With Node.js 18 or later:

```sh
npm install -g @difr/cli
```

With the .NET SDK 8 or later:

```sh
dotnet tool install -g difr
```

Both install the same prebuilt program for Windows, macOS or Linux, on x64 or
ARM64. To build it yourself with [Rust](https://rustup.rs):

```sh
git clone https://github.com/sarthax10/difr
cargo install --path difr/crates/difr
```

## Usage

```sh
difr old.xlsx new.xlsx
```

The format is detected for you. `--format` overrides it, and `difr --help` lists
every option.

| Format | How it is compared |
| --- | --- |
| XLSX, XLSM, XLSB, XLS, ODS | Cell by cell. Inserted rows and columns are recognised, and formulas that only shifted are ignored. |
| DOCX, DOCM | By paragraph, then by word. Headers, footers, footnotes and comments are included, and tracked changes count as accepted. |
| PDF | Word by word, so rewrapped paragraphs don't matter. |
| JSON, YAML | Value by value. Key order and formatting are ignored. |
| Other text | Line by line. |

JSON and YAML can also be compared with each other:

```console
$ difr config.json config.yaml
config.json → config.yaml
~ replicas: 2 → 4
~ image.tag: "4.1.0" → "4.2.0"
+ regions[2]: "ap-south-1"
- debug: true
```

### Git

Run this once in a repository:

```sh
difr git-setup
```

`git diff` now shows real changes for spreadsheets, Word documents and PDFs
there. The setup stays on your machine and adds nothing to your commits.

- `difr git-setup --global` covers every repository.
- `difr git-setup --remove` undoes it.
- `git show` and `git log -p` need `--ext-diff`.

### Scripts

The exit status is 0 for no differences, 1 for differences and 2 for errors.
`-q` prints nothing, so a script can check just that:

```sh
difr -q expected.xlsx report.xlsx || exit 1
```

`--json` prints every change in a structured form. Either file can be `-` for
standard input:

```sh
curl -s https://example.com/config.json | difr --json config.json -
```

## Limitations

- Formatting, images and charts are not compared in any format. Neither are
  comments and merged cells in spreadsheets.
- Password-protected files and scanned PDFs can't be read and are reported as
  errors. For old `.doc` files, difr only says whether they differ.
- A renamed sheet shows up as one removed and one added.

## Contributing

Bug reports are most useful with a small pair of files that shows the problem.
[CONTRIBUTING.md](https://github.com/sarthax10/difr/blob/main/CONTRIBUTING.md)
explains how to build and test difr and how to add a format. The comparison
engine is a separate library,
[`difr-core`](https://github.com/sarthax10/difr/tree/main/crates/difr-core).

## License

[MIT](https://github.com/sarthax10/difr/blob/main/LICENSE-MIT) or
[Apache 2.0](https://github.com/sarthax10/difr/blob/main/LICENSE-APACHE), at
your option.
