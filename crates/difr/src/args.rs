use std::ffi::OsString;

use clap::{Parser, Subcommand, ValueEnum};

const EXIT_CODES: &str = "\
Exit status:
  0  no differences
  1  differences found
  2  something went wrong";

/// See what changed inside spreadsheets, Word documents, PDFs, JSON and YAML
#[derive(Parser)]
#[command(version, after_help = EXIT_CODES, args_conflicts_with_subcommands = true)]
#[command(arg_required_else_help = true)]
pub struct Args {
    #[command(flatten)]
    pub compare: CompareArgs,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(clap::Args)]
pub struct CompareArgs {
    /// Original file, or - for standard input
    pub old: Option<String>,
    /// Changed file, or - for standard input
    pub new: Option<String>,
    /// Treat both files as this format instead of detecting it
    #[arg(short, long, value_enum)]
    pub format: Option<Format>,
    /// Print the differences as JSON
    #[arg(long)]
    pub json: bool,
    /// Print nothing, only set the exit status
    #[arg(short, long, conflicts_with = "json")]
    pub quiet: bool,
    /// When to use color
    #[arg(long, value_enum, default_value_t = Color::Auto, value_name = "WHEN")]
    pub color: Color,
}

#[derive(Subcommand)]
pub enum Command {
    /// Make `git diff` use difr for spreadsheets, Word documents and PDFs
    GitSetup {
        /// Set up every repository instead of just this one
        #[arg(long)]
        global: bool,
        /// Undo the setup
        #[arg(long)]
        remove: bool,
    },
    /// Called by Git
    #[command(hide = true)]
    GitDriver {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Color {
    Auto,
    Always,
    Never,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Format {
    Json,
    Yaml,
    Sheet,
    Word,
    Pdf,
    Text,
}

impl From<Format> for difr_core::Format {
    fn from(format: Format) -> Self {
        match format {
            Format::Json => Self::Json,
            Format::Yaml => Self::Yaml,
            Format::Sheet => Self::Sheet,
            Format::Word => Self::Word,
            Format::Pdf => Self::Pdf,
            Format::Text => Self::Text,
        }
    }
}
