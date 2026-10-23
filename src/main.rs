//! Command line adapter: parsing, output selection, and process exit status.

use std::io;
use std::process::ExitCode;

use clap::Parser;
use clap::error::ErrorKind;

use pascal_cli::cli::{self, Cli};
use pascal_cli::commands;
use pascal_cli::error::CliError;
use pascal_cli::output::{self, OutputFormat};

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
            return report(&cli::usage_error(&error), format);
        }
    };
    if matches!(cli.command, cli::Command::Mcp) {
        return match pascal_cli::mcp::run(std::time::Duration::from_secs(cli.global.timeout.get()))
            .await
        {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => report(&error, OutputFormat::Table),
        };
    }
    let format = OutputFormat::resolve(cli.global.output);
    match commands::run(&cli).await {
        Ok(result) => finish(output::print_success(&result, format), format),
        Err(error) => report(&error, format),
    }
}

fn finish(result: io::Result<()>, format: OutputFormat) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => report(&CliError::output(error), format),
    }
}

fn report(error: &CliError, format: OutputFormat) -> ExitCode {
    if let Err(write_error) = output::print_error(error, format)
        && write_error.kind() != io::ErrorKind::BrokenPipe
    {
        let _ = output::print_error(error, OutputFormat::Table);
    }
    ExitCode::from(error.exit_code)
}
