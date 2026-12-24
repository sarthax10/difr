use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use difr_core::{Input, compare};

use crate::args::Color;
use crate::{Result, render, warn_about_fallback};

const DRIVER: &str = "diff.difr.command";
const BLOCK_START: &str = "# difr: start";
const BLOCK_END: &str = "# difr: end";
const EXTENSIONS: &[&str] = &["xlsx", "xlsm", "xlsb", "xls", "ods", "docx", "docm", "pdf"];

pub fn setup(global: bool, remove: bool) -> Result<u8> {
    let scope = if global { "--global" } else { "--local" };
    let attributes = attributes_path(global)?;
    let existing = match fs::read_to_string(&attributes) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("{}: {err}", attributes.display()).into()),
    };
    let mut updated = without_block(&existing);

    if remove {
        if git(&["config", scope, "--get", DRIVER]).is_ok() {
            git(&["config", scope, "--unset", DRIVER])?;
        }
    } else {
        git(&["config", scope, DRIVER, "difr git-driver"])?;
        if !updated.is_empty() && !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push_str(BLOCK_START);
        for extension in EXTENSIONS {
            updated.push_str(&format!("\n*.{extension} diff=difr"));
        }
        updated.push_str(&format!("\n{BLOCK_END}\n"));
    }

    if updated != existing {
        if let Some(parent) = attributes.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&attributes, updated)?;
    }

    let action = if remove { "Removed from" } else { "Set up in" };
    println!("{action} {}", attributes.display());
    Ok(0)
}

fn without_block(text: &str) -> String {
    let Some(start) = text.find(BLOCK_START) else {
        return text.to_owned();
    };
    let Some(end) = text[start..].find(BLOCK_END) else {
        return text.to_owned();
    };
    let rest = &text[start + end + BLOCK_END.len()..];
    let rest = rest
        .strip_prefix("\r\n")
        .or(rest.strip_prefix('\n'))
        .unwrap_or(rest);
    format!("{}{rest}", &text[..start])
}

fn attributes_path(global: bool) -> Result<PathBuf> {
    if !global {
        return Ok(git(&["rev-parse", "--git-path", "info/attributes"])?.into());
    }
    if let Ok(path) = git(&[
        "config",
        "--global",
        "--type=path",
        "--get",
        "core.attributesFile",
    ]) {
        return Ok(path.into());
    }
    let config = match env::var_os("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => env::home_dir()
            .ok_or("cannot find your home folder")?
            .join(".config"),
    };
    Ok(config.join("git").join("attributes"))
}

fn git(args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .output()
        .map_err(|err| format!("cannot run git: {err}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(match message.trim() {
            "" => format!("git {} failed", args.join(" ")).into(),
            message => message.to_owned().into(),
        });
    }
    Ok(String::from_utf8(output.stdout)?.trim_end().to_owned())
}

/// Git passes: path old-file old-hex old-mode new-file new-hex new-mode.
/// Renames add the new path and a description.
///
/// Git aborts the whole diff if this fails, so problems are printed instead.
pub fn driver(args: &[OsString]) -> Result<u8> {
    let color = if env::var_os("GIT_PAGER_IN_USE").is_some() && env::var_os("NO_COLOR").is_none() {
        Color::Always
    } else {
        Color::Auto
    };
    let mut out = crate::stdout(color);

    let path = args
        .first()
        .ok_or("this command is meant to be run by Git")?;
    let path = path.to_string_lossy();
    let (Some(old_file), Some(new_file)) = (args.get(1), args.get(4)) else {
        writeln!(out, "{path}: unmerged")?;
        return Ok(0);
    };
    let new_path = args.get(7).map_or(path.clone(), |p| p.to_string_lossy());

    match (is_null(old_file), is_null(new_file)) {
        (true, _) => writeln!(out, "New file: {new_path}")?,
        (_, true) => writeln!(out, "Deleted file: {path}")?,
        _ => {
            let old = fs::read(old_file)?;
            let new = fs::read(new_file)?;
            match compare(&Input::new(&path, &old), &Input::new(&new_path, &new), None) {
                Ok(result) => {
                    warn_about_fallback(&result);
                    render::header(&mut out, &path, &new_path)?;
                    if result.diff.is_empty() {
                        writeln!(out, "Same content, but the files are not identical")?;
                    } else {
                        render::diff(&mut out, &result.diff)?;
                    }
                }
                Err(err) => writeln!(out, "Cannot compare {err}")?,
            }
        }
    }
    writeln!(out)?;
    out.flush()?;
    Ok(0)
}

fn is_null(file: &OsString) -> bool {
    let path = Path::new(file);
    path == Path::new("/dev/null") || file.eq_ignore_ascii_case("nul")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_the_block_keeps_other_lines() {
        let text =
            format!("*.png binary\n{BLOCK_START}\n*.pdf diff=difr\n{BLOCK_END}\n*.md text\n");
        assert_eq!(without_block(&text), "*.png binary\n*.md text\n");
        assert_eq!(without_block("*.md text\n"), "*.md text\n");
    }
}
