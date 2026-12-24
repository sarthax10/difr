# difr

`diff` for files that `diff` can't read.

```console
$ difr budget-v1.xlsx budget-v2.xlsx
budget-v1.xlsx → budget-v2.xlsx

Sheet "Marketing"
~ B2: 5000 → 7500
+ row 3: "Influencers", 2000
~ B6 (was B5): 7000 → 11500 (recalculated)
```

```console
$ difr contract-draft.pdf contract-final.pdf
contract-draft.pdf → contract-final.pdf

page 2
  the parties. Payment is due within [-30-] {+15 business+} days of the invoice date. Late
```

## Formats

| Format | Compared by |
| --- | --- |
| XLSX, XLSM, XLSB, XLS, ODS | Cell. Inserted rows and columns are recognised, and formulas that only shifted are ignored. |
| DOCX, DOCM | Paragraph, then word. Headers, footers, footnotes and comments are included, and tracked changes count as accepted. |
| PDF | Word, so rewrapped paragraphs don't matter |
| JSON, YAML | Value. Key order and formatting are ignored, and the two can be compared with each other. |
| Anything else that is text | Line |

## Install

```sh
npm install -g difr
```

or, with the .NET SDK 8 or later:

```sh
dotnet tool install -g difr
```

Both install a prebuilt program for Windows, macOS or Linux. To build it
yourself with [Rust](https://rustup.rs), run this in a clone of the repository:

```sh
cargo install --path crates/difr
```

## Git

```sh
difr git-setup
```

`git diff` now shows real changes for spreadsheets, Word documents and
PDFs in this repository.
Nothing is added to your commits. Use `--global` to cover every repository and
`--remove` to undo it. `git show` and `git log -p` need `--ext-diff`.

## Scripts

`--json` prints every change in a structured form, and `-q` prints nothing. The
exit status is 0 for no differences, 1 for differences and 2 for errors. Either
file can be `-` for standard input:

```sh
curl -s https://example.com/config.json | difr config.json -
```

The comparison engine is a separate library, [`difr-core`](crates/difr-core).

## Limitations

- Spreadsheet formatting, charts, comments and merged cells are not compared.
- Formatting and images in Word documents are not compared. Old `.doc` files are
  not supported.
- Images and layout in PDFs are not compared. Scanned PDFs have no text to
  compare and are reported as an error.
- A renamed sheet shows up as one removed and one added.
- Password-protected files can't be opened.

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option.
