mod common;

use std::fs;

use common::{Sandbox, workbook};

fn repository() -> Sandbox {
    let sandbox = Sandbox::new();
    sandbox.git(&["init", "-q"]);
    sandbox.write("budget.xlsx", workbook(&[("S", &[&["Ads", "100"]])]));
    sandbox.git(&["add", "budget.xlsx"]);
    sandbox.write("budget.xlsx", workbook(&[("S", &[&["Ads", "250"]])]));
    sandbox
}

#[test]
fn git_diff_shows_cells() {
    let sandbox = repository();
    assert!(sandbox.git(&["diff"]).stdout.contains("Binary files"));

    let setup = sandbox.difr(&["git-setup"]);
    assert_eq!(setup.code, 0, "{}", setup.stderr);
    let diff = sandbox.git(&["diff"]);
    assert_eq!(
        diff.stdout, "budget.xlsx\n\nSheet \"S\"\n~ B1: 100 → 250\n\n",
        "{}",
        diff.stderr
    );

    sandbox.difr(&["git-setup", "--remove"]);
    assert!(sandbox.git(&["diff"]).stdout.contains("Binary files"));
}

#[test]
fn unreadable_files_do_not_stop_git() {
    let sandbox = repository();
    sandbox.difr(&["git-setup"]);
    sandbox.write("budget.xlsx", "garbage");
    let diff = sandbox.git(&["diff"]);
    assert_eq!(diff.code, 0, "{}", diff.stderr);
    assert!(
        diff.stdout
            .contains("Cannot compare budget.xlsx: invalid spreadsheet")
    );
}

#[test]
fn added_and_deleted_files() {
    let sandbox = repository();
    sandbox.difr(&["git-setup"]);
    assert_eq!(
        sandbox.git(&["diff", "--cached"]).stdout,
        "New file: budget.xlsx\n\n"
    );
    fs::remove_file(sandbox.path().join("budget.xlsx")).unwrap();
    assert_eq!(
        sandbox.git(&["diff"]).stdout,
        "Deleted file: budget.xlsx\n\n"
    );
}

#[test]
fn global_setup_is_repeatable_and_keeps_other_attributes() {
    let sandbox = repository();
    let attributes = sandbox.path().join("config/git/attributes");
    fs::create_dir_all(attributes.parent().unwrap()).unwrap();
    fs::write(&attributes, "*.png binary").unwrap();

    sandbox.difr(&["git-setup", "--global"]);
    let once = fs::read_to_string(&attributes).unwrap();
    sandbox.difr(&["git-setup", "--global"]);
    assert_eq!(fs::read_to_string(&attributes).unwrap(), once);
    assert!(sandbox.git(&["diff"]).stdout.contains("~ B1: 100 → 250"));

    sandbox.difr(&["git-setup", "--global", "--remove"]);
    assert_eq!(fs::read_to_string(&attributes).unwrap(), "*.png binary\n");
}

#[test]
fn local_setup_needs_a_repository() {
    let run = Sandbox::new().difr(&["git-setup"]);
    assert_eq!(run.code, 2);
    assert!(
        run.stderr.contains("not a git repository"),
        "{}",
        run.stderr
    );
}
