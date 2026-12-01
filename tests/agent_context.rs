//! The agent guide is printed as text and names only commands, flags, tools,
//! and codes that exist, so it cannot drift from the CLI it describes.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use clap::CommandFactory;
use pascal_cli::{agent::CONTEXT, cli::Cli, commands::schema, params::SchemaParams};

/// Public API error codes the guide names that the CLI only passes through.
const API_CODES: [&str; 2] = ["INVALID_PRICE", "RESTING_ORDER_LIMIT_EXCEEDED"];

/// Inline code spans: the text between pairs of backticks.
fn spans() -> Vec<&'static str> {
    CONTEXT.split('`').skip(1).step_by(2).collect()
}

fn longs(command: &clap::Command, out: &mut BTreeSet<String>) {
    out.extend(
        command
            .get_arguments()
            .filter_map(|a| a.get_long().map(str::to_owned)),
    );
    for sub in command.get_subcommands() {
        longs(sub, out);
    }
}

fn source(dir: &Path, out: &mut String) {
    for entry in std::fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            source(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push_str(&std::fs::read_to_string(path).expect("source file"));
        }
    }
}

#[test]
fn the_guide_prints_as_text_whatever_the_output_format() {
    for args in [
        &["agent", "context"][..],
        &["agent", "context", "-o", "json"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_pascal"))
            .args(args)
            .output()
            .expect("CLI");
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).expect("text"), CONTEXT);
    }
    assert!(CONTEXT.starts_with("# "));
}

#[test]
fn every_command_flag_tool_and_code_in_the_guide_exists() {
    let mut root = Cli::command();
    root.build();
    let mut flags = BTreeSet::new();
    longs(&root, &mut flags);
    let tools: BTreeSet<_> = schema::run(&SchemaParams { command: vec![] })
        .expect("catalog")
        .data
        .commands
        .iter()
        .map(|c| format!("pascal_{}", c.command.replace([' ', '-'], "_")))
        .collect();
    let mut code = String::new();
    source(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut code,
    );

    let mut checked = 0;
    for span in spans() {
        let words: Vec<&str> = span.split_whitespace().collect();
        // Command paths: follow subcommands until a leaf, which takes the rest as arguments.
        if words.first() == Some(&"pascal") && words.len() > 1 {
            let mut command = &root;
            for word in &words[1..] {
                if !command.has_subcommands() {
                    break;
                }
                command = command
                    .find_subcommand(word)
                    .unwrap_or_else(|| panic!("`{span}`: no command `{word}`"));
            }
            assert!(
                !command.has_subcommands(),
                "`{span}` names a group, not a command"
            );
            checked += 1;
        }
        for word in &words {
            if let Some(flag) = word.strip_prefix("--") {
                assert!(flags.contains(flag), "`{span}`: no flag --{flag}");
                checked += 1;
            }
            if word.starts_with("pascal_") {
                assert!(tools.contains(*word), "no MCP tool {word}");
                checked += 1;
            }
            let constant = word.len() > 3
                && word.contains('_')
                && word
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_');
            if constant {
                assert!(
                    code.contains(&format!("\"{word}\"")) || API_CODES.contains(word),
                    "{word} is neither a CLI code or variable nor a listed API code"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 40, "the guide's code spans were not found");
}
