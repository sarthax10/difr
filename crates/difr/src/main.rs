mod args;
mod git;
mod render;

use std::error::Error;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use anstream::{AutoStream, ColorChoice};
use clap::Parser;
use difr_core::{Comparison, Input, PDF_THREAD_NAME, compare};

use args::{Args, Color, Command, CompareArgs};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const NO_DIFFERENCES: u8 = 0;
const DIFFERENCES: u8 = 1;
const FAILURE: u8 = 2;

fn main() -> ExitCode {
    silence_pdf_panics();

    let args = Args::parse();
    let result = match args.command {
        Some(Command::GitSetup { global, remove }) => git::setup(global, remove),
        Some(Command::GitDriver { args }) => git::driver(&args),
        None => run(&args.compare),
    };

    match result {
        Ok(code) => ExitCode::from(code),
        Err(err) if is_broken_pipe(&*err) => ExitCode::from(DIFFERENCES),
        Err(err) => {
            eprintln!("difr: {err}");
            ExitCode::from(FAILURE)
        }
    }
}

fn run(args: &CompareArgs) -> Result<u8> {
    let (Some(old_path), Some(new_path)) = (&args.old, &args.new) else {
        return Err("two files are required".into());
    };
    if old_path == "-" && new_path == "-" {
        return Err("only one side can be read from standard input".into());
    }
    let old = read(old_path)?;
    let new = read(new_path)?;

    // Standard input has no extension, so assume it matches the other side.
    let name_of = |path: &str, other: &str| match (path, Path::new(other).extension()) {
        ("-", Some(ext)) => format!("stdin.{}", ext.display()),
        ("-", None) => "stdin".to_owned(),
        _ => path.to_owned(),
    };
    let old_name = name_of(old_path, new_path);
    let new_name = name_of(new_path, old_path);

    let result = compare(
        &Input::new(&old_name, &old),
        &Input::new(&new_name, &new),
        args.format.map(Into::into),
    )?;
    let code = if result.diff.is_empty() {
        NO_DIFFERENCES
    } else {
        DIFFERENCES
    };

    if args.quiet {
        return Ok(code);
    }
    if args.json {
        return match print_json(&result) {
            Err(err) if err.kind() != io::ErrorKind::BrokenPipe => Err(err.into()),
            _ => Ok(code),
        };
    }

    warn_about_fallback(&result);
    if result.diff.is_empty() {
        if old != new {
            eprintln!("difr: same content, but the files are not identical");
        }
    } else {
        let mut out = stdout(args.color);
        render::header(&mut out, old_path, new_path)?;
        render::diff(&mut out, &result.diff)?;
        out.flush()?;
    }
    Ok(code)
}

fn print_json(result: &Comparison) -> io::Result<()> {
    let mut out = io::stdout().lock();
    serde_json::to_writer_pretty(&mut out, result)?;
    writeln!(out)
}

fn read(path: &str) -> Result<Vec<u8>> {
    if path == "-" {
        let mut bytes = Vec::new();
        io::stdin().read_to_end(&mut bytes)?;
        return Ok(bytes);
    }
    fs::read(path).map_err(|err| format!("{path}: {err}").into())
}

fn stdout(color: Color) -> io::BufWriter<AutoStream<io::Stdout>> {
    let stdout = io::stdout();
    let choice = match color {
        Color::Always => ColorChoice::Always,
        Color::Never => ColorChoice::Never,
        Color::Auto if stdout.is_terminal() => AutoStream::choice(&stdout),
        Color::Auto => ColorChoice::Never,
    };
    io::BufWriter::new(AutoStream::new(stdout, choice))
}

fn warn_about_fallback(result: &Comparison) {
    if let Some(reason) = &result.fallback {
        eprintln!("difr: {reason}; comparing as text");
    }
}

fn is_broken_pipe(err: &(dyn Error + 'static)) -> bool {
    err.downcast_ref::<io::Error>()
        .is_some_and(|err| err.kind() == io::ErrorKind::BrokenPipe)
}

/// These are caught and reported as ordinary errors.
fn silence_pdf_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().name() != Some(PDF_THREAD_NAME) {
            default(info);
        }
    }));
}
