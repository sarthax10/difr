mod common;

use common::{Run, Sandbox, docx, pdf, workbook};
use serde_json::Value;

fn compare(old: (&str, &[u8]), new: (&str, &[u8])) -> Run {
    let sandbox = Sandbox::new();
    sandbox.write(old.0, old.1);
    sandbox.write(new.0, new.1);
    sandbox.difr(&[old.0, new.0])
}

fn compare_sheets(old: &[(&str, &[&[&str]])], new: &[(&str, &[&[&str]])]) -> Run {
    compare(("old.xlsx", &workbook(old)), ("new.xlsx", &workbook(new)))
}

#[test]
fn json_against_yaml() {
    let run = compare(
        ("a.json", br#"{"name": "api", "port": 80}"#),
        ("b.yaml", b"port: 8080\nname: api\n"),
    );
    assert_eq!(run.stdout, "a.json → b.yaml\n~ port: 80 → 8080\n");
    assert_eq!(run.code, 1);
}

#[test]
fn reformatted_json_has_no_differences() {
    let run = compare(
        ("a.json", br#"{"a":1,"b":2}"#),
        ("b.json", b"{\n \"b\": 2,\n \"a\": 1\n}"),
    );
    assert_eq!(run.stdout, "");
    assert_eq!(
        run.stderr,
        "difr: same content, but the files are not identical\n"
    );
    assert_eq!(run.code, 0);
}

#[test]
fn broken_json_is_compared_as_text() {
    let run = compare(("a.json", b"{\n"), ("b.json", b"{}\n"));
    assert!(run.stderr.contains("invalid JSON"), "{}", run.stderr);
    assert!(run.stdout.contains("- {\n+ {}\n"), "{}", run.stdout);
    assert_eq!(run.code, 1);
}

#[test]
fn budget_spreadsheet() {
    let run = compare_sheets(
        &[(
            "Marketing",
            &[
                &["Item", "Cost"],
                &["Search ads", "5000"],
                &["Print flyers", "800"],
                &["Events", "1200"],
                &["Total", "=SUM(B2:B4)|7000"],
            ],
        )],
        &[(
            "Marketing",
            &[
                &["Item", "Cost"],
                &["Search ads", "7500"],
                &["Influencers", "2000"],
                &["Podcasts", "300"],
                &["Print flyers", "800"],
                &["Events", "1200"],
                &["Total", "=SUM(B2:B6)|11800"],
            ],
        )],
    );
    assert_eq!(
        run.stdout,
        "\
old.xlsx → new.xlsx

Sheet \"Marketing\"
~ B2: 5000 → 7500
+ row 3: \"Influencers\", 2000
+ row 4: \"Podcasts\", 300
~ B7 (was B5): 7000 → 11800 (recalculated)
"
    );
}

#[test]
fn inserted_row_does_not_disturb_formulas_below() {
    let run = compare_sheets(
        &[
            (
                "Data",
                &[
                    &["a", "1", "=B1*2|2"],
                    &["b", "2", "=B2*2|4"],
                    &["c", "3", "=B3*2|6"],
                ],
            ),
            ("Summary", &[&["Last", "=Data!C3|6"]]),
        ],
        &[
            (
                "Data",
                &[
                    &["a", "1", "=B1*2|2"],
                    &["new", "9", "=B2*2|18"],
                    &["b", "2", "=B3*2|4"],
                    &["c", "3", "=B4*2|6"],
                ],
            ),
            ("Summary", &[&["Last", "=Data!C4|6"]]),
        ],
    );
    assert_eq!(
        run.stdout,
        "old.xlsx → new.xlsx\n\nSheet \"Data\"\n+ row 2: \"new\", 9, 18\n"
    );
}

#[test]
fn inserted_column_and_changed_formula() {
    let run = compare_sheets(
        &[(
            "S",
            &[
                &["Name", "Qty"],
                &["nut", "4"],
                &["bolt", "6"],
                &["", "=SUM(B2:B3)|10"],
            ],
        )],
        &[(
            "S",
            &[
                &["Name", "Unit", "Qty"],
                &["nut", "kg", "4"],
                &["bolt", "kg", "6"],
                &["", "", "=MAX(C2:C3)|6"],
            ],
        )],
    );
    assert!(
        run.stdout
            .contains("+ column B: \"Unit\", \"kg\", \"kg\"\n"),
        "{}",
        run.stdout
    );
    assert!(
        run.stdout
            .contains("~ C4 (was B4): =SUM(B2:B3) [10] → =MAX(C2:C3) [6]\n"),
        "{}",
        run.stdout
    );
    assert_eq!(run.stdout.lines().count(), 5, "{}", run.stdout);
}

#[test]
fn numbers_and_text_that_look_alike_differ() {
    let sandbox = Sandbox::new();
    let mut book = rust_xlsxwriter::Workbook::new();
    book.add_worksheet()
        .set_name("S")
        .unwrap()
        .write_string(0, 0, "5")
        .unwrap();
    sandbox.write("old.xlsx", workbook(&[("S", &[&["5"]])]));
    sandbox.write("new.xlsx", book.save_to_buffer().unwrap());
    assert!(
        sandbox
            .difr(&["old.xlsx", "new.xlsx"])
            .stdout
            .contains("~ A1: 5 → \"5\"")
    );
}

#[test]
fn added_and_removed_sheets() {
    let run = compare_sheets(
        &[("Keep", &[&["a"]]), ("Gone", &[&["b"]])],
        &[("Keep", &[&["a"]]), ("Fresh", &[&["c"]])],
    );
    assert_eq!(
        run.stdout,
        "old.xlsx → new.xlsx\n\n- Sheet \"Gone\"\n\n+ Sheet \"Fresh\"\n"
    );
}

#[test]
fn pdf_ignores_rewrapping() {
    let old = pdf(&[
        &["This agreement starts on signing."],
        &["Payment is due within 30 days of the", "invoice date."],
    ]);
    let new = pdf(&[
        &["This agreement starts on signing."],
        &[
            "Payment is due within 15 business",
            "days of the invoice date.",
        ],
    ]);
    let run = compare(("old.pdf", &old), ("new.pdf", &new));
    assert_eq!(
        run.stdout,
        "\
old.pdf → new.pdf

page 2
  on signing. Payment is due within [-30-] {+15 business+} days of the invoice date.
"
    );
}

#[test]
fn pdf_without_text_is_an_error() {
    let run = compare(("a.pdf", &pdf(&[&[]])), ("b.pdf", &pdf(&[&["text"]])));
    assert!(
        run.stderr.contains("a.pdf: no text found"),
        "{}",
        run.stderr
    );
    assert_eq!(run.code, 2);
}

#[test]
fn damaged_files_are_errors() {
    for name in ["a.pdf", "a.xlsx", "a.docx"] {
        let run = compare((name, b"garbage"), (&format!("b{name}"), b"more garbage"));
        assert!(
            run.stderr.starts_with(&format!("difr: {name}: invalid")),
            "{}",
            run.stderr
        );
        assert_eq!(run.code, 2);
    }
}

#[test]
fn different_kinds_of_file() {
    let run = compare(("a.json", b"{}"), ("b.pdf", b"%PDF-"));
    assert_eq!(run.stderr, "difr: cannot compare JSON with PDF\n");
    assert_eq!(run.code, 2);
}

#[test]
fn json_output() {
    let sandbox = Sandbox::new();
    sandbox.write("a.json", r#"{"port": 80}"#);
    sandbox.write("b.json", r#"{"port": 8080}"#);
    let run = sandbox.difr(&["--json", "a.json", "b.json"]);
    let output: Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(
        output,
        serde_json::json!({
            "format": "json",
            "type": "tree",
            "changes": [{"path": "port", "kind": "changed", "old": 80, "new": 8080}]
        })
    );
}

#[test]
fn standard_input_takes_the_other_format() {
    let sandbox = Sandbox::new();
    sandbox.write("a.yaml", "x: 1\n");
    let run = sandbox.difr_with_stdin(&["a.yaml", "-"], "x: 2\n");
    assert_eq!(run.stdout, "a.yaml → -\n~ x: 1 → 2\n");
}

#[test]
fn closed_output_is_not_an_error() {
    let sandbox = Sandbox::new();
    sandbox.write("a.json", "[1]");
    for (args, input, code) in [
        (&["a.json", "-"][..], "[2]", 1),
        (&["--json", "a.json", "-"], "[2]", 1),
        (&["--json", "a.json", "-"], "[1]", 0),
    ] {
        let run = sandbox.difr_with_closed_stdout(args, input);
        assert_eq!(run.stderr, "", "{args:?} {input}");
        assert_eq!(run.code, code, "{args:?} {input}");
    }
}

#[test]
fn quiet_only_sets_the_exit_status() {
    let sandbox = Sandbox::new();
    sandbox.write("a.txt", "a");
    sandbox.write("b.txt", "b");
    let run = sandbox.difr(&["-q", "a.txt", "b.txt"]);
    assert_eq!((run.code, run.stdout.as_str()), (1, ""));
    assert_eq!(sandbox.difr(&["-q", "a.txt", "a.txt"]).code, 0);
    assert_eq!(sandbox.difr(&["-q", "a.txt", "missing.txt"]).code, 2);
}

#[test]
fn terminal_escapes_are_neutralised() {
    let run = compare(("a.txt", b"safe"), ("b.txt", b"\x1b[2Jcleared"));
    assert!(run.stdout.contains(r"+ \u{1b}[2Jcleared"), "{}", run.stdout);
}

#[test]
fn recalculated_cells_are_summarised() {
    let sheet = |factor: usize| {
        let mut rows = vec![vec!["Factor".to_owned(), factor.to_string()]];
        rows.extend((2..=30).map(|i| vec![format!("item {i}"), format!("={i}*B1|{}", i * factor)]));
        let rows: Vec<Vec<&str>> = rows
            .iter()
            .map(|r| r.iter().map(String::as_str).collect())
            .collect();
        let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
        workbook(&[("S", &rows)])
    };
    let run = compare(("a.xlsx", &sheet(1)), ("b.xlsx", &sheet(2)));
    assert!(run.stdout.contains("~ B1: 1 → 2\n"), "{}", run.stdout);
    assert!(
        run.stdout.ends_with("  … 19 more recalculated cells\n"),
        "{}",
        run.stdout
    );
}

#[test]
fn word_document() {
    let old = docx(&[
        (
            "document",
            &[
                "Service agreement",
                "Payment is due within 30 days of the invoice date.",
                "The supplier may use subcontractors.",
                "This agreement is governed by the laws of India.",
            ],
        ),
        ("footnotes", &["Excluding public holidays."]),
    ]);
    let new = docx(&[
        (
            "document",
            &[
                "Service agreement",
                "Late payments accrue interest.",
                "Payment is due within 15 business days of the invoice date.",
                "This agreement is governed by the laws of India.",
            ],
        ),
        ("footnotes", &["Including public holidays."]),
    ]);
    let run = compare(("old.docx", &old), ("new.docx", &new));
    assert_eq!(
        run.stdout,
        "\
old.docx → new.docx

paragraph 2
  {+Late payments accrue interest.+}

paragraph 2 → 3
  Payment is due within [-30-] {+15 business+} days of the invoice date.

paragraph 3
  [-The supplier may use subcontractors.-]

footnotes, paragraph 1
  [-Excluding-] {+Including+} public holidays.
"
    );
}

#[test]
fn spreadsheet_named_as_word_is_an_error() {
    let sheet = workbook(&[("S", &[&["a"]])]);
    let run = compare(
        ("a.docx", &sheet),
        ("b.docx", &docx(&[("document", &["a"])])),
    );
    assert_eq!(run.code, 2, "{}", run.stdout);
}
