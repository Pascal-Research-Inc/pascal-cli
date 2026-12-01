//! The agent guide, skills, README, and docs name only commands, flags, tools, and
//! codes that exist, so they cannot drift from the CLI they describe.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use clap::CommandFactory;
use pascal_cli::{
    agent::{CONTEXT, SKILLS},
    cli::Cli,
    commands::schema,
    params::SchemaParams,
};

/// Public API error codes the guide names that the CLI only passes through.
const API_CODES: [&str; 2] = ["INVALID_PRICE", "RESTING_ORDER_LIMIT_EXCEEDED"];

/// Code: the text between pairs of backticks, including fenced blocks.
fn spans(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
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
fn every_command_flag_tool_and_code_in_the_docs_exists() {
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
    let root_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut code = String::new();
    source(&root_dir.join("src"), &mut code);
    let installer = std::fs::read_to_string(root_dir.join("install.sh")).expect("installer");
    let read = |path: &str| std::fs::read_to_string(root_dir.join(path)).expect("document");
    let pages: Vec<(&str, String)> = [
        "README.md",
        "docs/commands.md",
        "docs/trading.md",
        "docs/agents.md",
        "docs/development.md",
    ]
    .into_iter()
    .map(|path| (path, read(path)))
    .collect();

    let documents = std::iter::once(("context", CONTEXT))
        .chain(SKILLS)
        .chain(pages.iter().map(|(path, text)| (*path, text.as_str())));
    for (document, text) in documents {
        let mut checked = 0;
        // Inline spans and fenced blocks, one line at a time.
        for line in spans(text).into_iter().flat_map(str::lines) {
            let words: Vec<&str> = line.split_whitespace().collect();
            // Commands for other programs, such as cargo or curl, are not checked.
            let other = ["cargo", "curl", "git", "just", "export"];
            if words.first().is_some_and(|first| other.contains(first)) || words.contains(&"|") {
                continue;
            }
            // Command paths: follow subcommands until a leaf, which takes the rest as arguments.
            if words.first() == Some(&"pascal") && words.len() > 1 {
                let mut command = &root;
                for word in &words[1..] {
                    if !command.has_subcommands() {
                        break;
                    }
                    command = command
                        .find_subcommand(word)
                        .unwrap_or_else(|| panic!("{document}: `{line}`: no command `{word}`"));
                }
                assert!(
                    !command.has_subcommands(),
                    "{document}: `{line}` names a group, not a command"
                );
                checked += 1;
            }
            for word in words.iter().map(|w| w.split('=').next().unwrap_or(w)) {
                if let Some(flag) = word.strip_prefix("--").filter(|flag| !flag.is_empty()) {
                    assert!(
                        flags.contains(flag),
                        "{document}: `{line}`: no flag --{flag}"
                    );
                    checked += 1;
                }
                if word.starts_with("pascal_") {
                    assert!(tools.contains(word), "{document}: no MCP tool {word}");
                    checked += 1;
                }
                // In a command line, capitalized words are placeholders, such as SYMBOL.
                let constant = words.first() != Some(&"pascal")
                    && word.len() > 3
                    && word.contains('_')
                    && word
                        .bytes()
                        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_');
                if constant {
                    assert!(
                        code.contains(&format!("\"{word}\""))
                            || installer.contains(word)
                            || API_CODES.contains(&word),
                        "{document}: {word} is neither a CLI code or variable nor a listed API code"
                    );
                    checked += 1;
                }
            }
        }
        // Development notes are mostly cargo and git commands, so little is checked there.
        if document != "docs/development.md" {
            assert!(checked > 5, "{document}: its code spans were not found");
        }
    }
}

#[test]
fn skills_have_valid_front_matter() {
    for (name, text) in SKILLS {
        let front = text
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .map(|(front, _)| front)
            .unwrap_or_else(|| panic!("{name}: no front matter"));
        let field = |key: &str| {
            front
                .lines()
                .find_map(|line| line.strip_prefix(&format!("{key}: ")))
                .unwrap_or_else(|| panic!("{name}: no {key}"))
        };
        // The Agent Skills format: a lowercase name matching the folder, and a
        // description of at most 1,024 characters that says when to use the skill.
        assert_eq!(field("name"), name);
        assert!(name.len() <= 64 && name.bytes().all(|c| c.is_ascii_lowercase() || c == b'-'));
        let description = field("description");
        assert!(
            !description.is_empty() && description.len() <= 1024,
            "{name}"
        );
        assert!(description.contains("Use "), "{name}: say when to use it");
    }
}
