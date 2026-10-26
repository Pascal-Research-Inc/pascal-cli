//! Command line adapter: parsing, output selection, and process exit status.

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

use clap::Parser;
use clap::error::ErrorKind;

use pascal_cli::cli::{self, Cli};
use pascal_cli::commands;
use pascal_cli::credentials::{self, Credentials, Identity};
use pascal_cli::error::CliError;
use pascal_cli::output::{self, OutputFormat};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    let mut cli = match Cli::try_parse_from(&args) {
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
    let format = OutputFormat::resolve(cli.global.output);
    if cli.global.dry_run && !matches!(cli.command, cli::Command::Order(_)) {
        return report(
            &CliError::usage("--dry-run is only available for order commands"),
            format,
        );
    }
    if let cli::Command::Mcp(params) = &cli.command {
        return match pascal_cli::mcp::run(
            std::time::Duration::from_secs(cli.global.timeout.get()),
            params.enable_trading,
            cli.global.config.as_deref(),
        )
        .await
        {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => report(&error, OutputFormat::Table),
        };
    }
    if matches!(cli.command, cli::Command::Watch(_))
        && let Err(error) = cli
            .command
            .resolve_owner(|| credentials::configured_owner(cli.global.config.as_deref()))
    {
        return report(&error, format);
    }
    if let cli::Command::Watch(command) = &cli.command {
        return match pascal_cli::watch::run(
            command,
            std::time::Duration::from_secs(cli.global.timeout.get()),
            format,
        )
        .await
        {
            Ok(()) => ExitCode::SUCCESS,
            Err(pascal_cli::watch::Error::Output(error)) => finish(Err(error), format),
            Err(pascal_cli::watch::Error::Api(error)) => report(&error, format),
        };
    }
    let credentials = match prepare_order(&mut cli) {
        Ok(credentials) => credentials,
        Err(error) => return report(&error, format),
    };
    match commands::run(&mut cli, credentials.as_ref()).await {
        Ok(result) => finish(output::print_success(&result, format), format),
        Err(error) => report(&error, format),
    }
}

fn prepare_order(cli: &mut Cli) -> Result<Option<Credentials>, CliError> {
    let cli::Command::Order(command) = &mut cli.command else {
        return Ok(None);
    };
    if cli.global.dry_run {
        return Ok(None);
    }
    command.validate()?;
    let credentials = Credentials::load(&credentials::config_path(cli.global.config.as_deref())?)?;
    if command
        .owner()
        .is_some_and(|owner| owner.as_str() != credentials.owner.as_str())
    {
        return Err(CliError::usage(
            "requested owner does not match the configured owner",
        ));
    }
    command
        .owner_mut()
        .get_or_insert_with(|| credentials.owner.clone());
    authorize(command, &credentials.identity(), cli.global.yes)?;
    Ok(Some(credentials))
}

fn authorize(command: &cli::OrderCommand, identity: &Identity, yes: bool) -> Result<(), CliError> {
    if yes {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        return Err(CliError::usage(
            "order writes require --yes when stdin is not a terminal",
        ));
    }
    let summary = serde_json::to_string_pretty(command).expect("public order parameters");
    let mut stderr = io::stderr().lock();
    writeln!(
        stderr,
        "Submit this order operation to production?\nOwner: {}\nSigner: {}\n{summary}\nConfirm [y/N]:",
        identity.owner, identity.signer,
    )
    .map_err(CliError::output)?;
    stderr.flush().map_err(CliError::output)?;
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(CliError::output)?;
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        return Err(CliError::usage("order operation cancelled"));
    }
    Ok(())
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
