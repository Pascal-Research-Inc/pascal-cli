//! Command line tool for Pascal.

mod api;
mod cli;
mod commands;
mod credentials;
mod error;
mod mcp;
mod output;

use std::io;
use std::process::ExitCode;

use clap::Parser;
use clap::error::ErrorKind;

use crate::cli::Cli;
use crate::error::CliError;
use crate::output::OutputFormat;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let cli = match Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(error) => {
            if matches!(
                error.kind(),
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion
            ) {
                return finish(error.print(), OutputFormat::Table);
            }
            let format = cli::error_output(&args[1..]);
            if matches!(format, OutputFormat::Table) {
                let _ = error.print();
                return ExitCode::from(2);
            }
            return report(cli::usage_error(&error), format);
        }
    };
    let format = OutputFormat::resolve(cli.output);
    match commands::run(cli).await {
        Ok(success) => finish(output::print_success(&success, format), format),
        Err(error) => report(error, format),
    }
}

fn finish(result: io::Result<()>, format: OutputFormat) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // A consumer such as `head` can close the pipe before we finish writing.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => report(CliError::output(error), format),
    }
}

fn report(error: CliError, format: OutputFormat) -> ExitCode {
    if let Err(write_error) = output::print_error(&error, format)
        && write_error.kind() != io::ErrorKind::BrokenPipe
    {
        // stdout may be the reason the command failed.
        let _ = output::print_error(&error, OutputFormat::Table);
    }
    ExitCode::from(error.exit_code)
}
