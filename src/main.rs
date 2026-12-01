//! Command line adapter: parsing, output selection, and process exit status.

use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

use clap::Parser;
use clap::error::ErrorKind;

use pascal_cli::cli::{self, Cli, OrderGroup};
use pascal_cli::commands;
use pascal_cli::credentials::{Credentials, Identity};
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
    // Like --help, the agent guide is text for reading, whatever the output format.
    if let cli::Command::Agent(cli::AgentCommand::Context) = &cli.command {
        let guide = pascal_cli::agent::CONTEXT.as_bytes();
        return finish(io::stdout().lock().write_all(guide), format);
    }
    if let cli::Command::Mcp(params) = &cli.command {
        return match pascal_cli::mcp::run(
            std::time::Duration::from_secs(cli.global.timeout.get()),
            params.enable_trading,
            params.max_order_usd.clone(),
            cli.global.config.as_deref(),
        )
        .await
        {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => report(&error, OutputFormat::Table),
        };
    }
    if matches!(cli.command, cli::Command::Watch(_))
        && let Err(error) =
            commands::resolve_defaults(&mut cli.command, None, cli.global.config.as_deref())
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
        Ok(result) => {
            let printed = finish(output::print_success(&result, format), format);
            // A batch with failed items succeeds as a response but not as a whole.
            match result.exit_code() {
                0 => printed,
                code => ExitCode::from(code),
            }
        }
        Err(error) => report(&error, format),
    }
}

/// Load credentials and confirm an order write before anything is signed.
fn prepare_order(cli: &mut Cli) -> Result<Option<Credentials>, CliError> {
    let cli::Command::Order(order) = &cli.command else {
        return Ok(None);
    };
    // Reads need no key, and a dry run never loads one.
    if order.write_options().is_none_or(|write| write.dry_run) {
        return Ok(None);
    }
    order.validate()?;
    let config = cli.global.config.as_deref();
    let credentials = Credentials::load(config)?;
    commands::resolve_defaults(&mut cli.command, Some(&credentials), config)?;
    commands::check_max_order(&cli.command, None)?;
    if let cli::Command::Order(order) = &cli.command {
        authorize(order, &credentials.identity())?;
    }
    Ok(Some(credentials))
}

fn authorize(order: &OrderGroup, identity: &Identity) -> Result<(), CliError> {
    if order.write_options().is_some_and(|write| write.yes) {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        return Err(CliError::usage(
            "order writes require --yes when stdin is not a terminal",
        ));
    }
    let summary = match order {
        OrderGroup::Batch(batch) => {
            let items: Vec<_> = batch.orders.iter().map(describe).collect();
            format!(
                "{} orders in one request:\n{}",
                items.len(),
                items.join("\n")
            )
        }
        OrderGroup::Write(command) => describe(command),
        OrderGroup::Read(_) => unreachable!("reads are never confirmed"),
    };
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

/// An order as entered, followed by the bid or ask it becomes for buys and sells.
fn describe(command: &cli::OrderCommand) -> String {
    let mut text = serde_json::to_string_pretty(command).expect("public order parameters");
    if let Some(order) = command.exchange_order() {
        text += "\nSent to the exchange as:\n";
        text += &serde_json::to_string_pretty(&order).expect("exchange order");
    }
    text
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
