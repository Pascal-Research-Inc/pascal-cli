//! Material for AI agents, built into the binary so it always matches this version.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use clap::{Args, ValueEnum};
use ring::digest::{SHA256, digest};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{Category, CliError};
use crate::response::Success;

/// The runtime guide printed by `pascal agent context`.
pub const CONTEXT: &str = include_str!("../agent/context.md");

/// Skills installed by `pascal agent install`, by name.
pub const SKILLS: [(&str, &str); 2] = [
    ("pascal", include_str!("../agent/skills/pascal/SKILL.md")),
    (
        "pascal-setup",
        include_str!("../agent/skills/pascal-setup/SKILL.md"),
    ),
];

const STAMP: &str = "<!-- Installed by pascal agent install, which updates this file only while it is unchanged; run it with --force to replace local edits. sha256:";

#[derive(Debug, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// Claude Code: ~/.claude/skills, or .claude/skills in the project.
    Claude,
    /// Codex: ~/.agents/skills, or .agents/skills in the project.
    Codex,
}

#[derive(Debug, Default, Clone, Copy, ValueEnum, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Every project of this user.
    #[default]
    User,
    /// The project in the current directory.
    Project,
}

#[derive(Debug, Args, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstallParams {
    /// Agent host to install the skills for.
    #[arg(long, value_enum)]
    pub target: Target,
    /// Install for this user, or for the project in the current directory.
    #[arg(long, value_enum, default_value = "user")]
    #[serde(default)]
    pub scope: Scope,
    /// Replace skill files even if they were edited after installation.
    #[arg(long)]
    #[serde(default)]
    pub force: bool,
}

pub type InstallResult = Success<Installed>;

/// Where each skill was written and what happened to it.
#[derive(Serialize, JsonSchema)]
pub struct Installed {
    pub target: Target,
    pub scope: Scope,
    pub skills: Vec<InstalledSkill>,
}

#[derive(Serialize, JsonSchema)]
pub struct InstalledSkill {
    /// Skill name, which is also its folder name.
    pub name: String,
    /// Absolute path of the skill's SKILL.md.
    pub path: String,
    pub action: Action,
}

/// installed: newly written. updated: replaced an unedited older copy. unchanged:
/// already current. kept_local_edits: edited after installation, so left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Installed,
    Updated,
    Unchanged,
    KeptLocalEdits,
}

/// Write each skill into the host's skills folder. Running it again is safe: it
/// updates copies it installed and keeps files edited since, unless `force` is set.
pub fn install(params: &InstallParams) -> Result<InstallResult, CliError> {
    let base = match params.scope {
        Scope::User => std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| failure("HOME is not set"))?,
        Scope::Project => std::env::current_dir()
            .map_err(|error| failure(&format!("cannot read the current directory: {error}")))?,
    };
    let root = base.join(match params.target {
        Target::Claude => ".claude/skills",
        Target::Codex => ".agents/skills",
    });
    let mut skills = Vec::new();
    for (name, content) in SKILLS {
        let path = root.join(name).join("SKILL.md");
        let stamped = stamp(content);
        let action = match fs::read_to_string(&path) {
            Ok(existing) if existing == stamped => Action::Unchanged,
            Ok(existing) if params.force || unedited(&existing) => {
                write(&path, &stamped)?;
                Action::Updated
            }
            Ok(_) => Action::KeptLocalEdits,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                write(&path, &stamped)?;
                Action::Installed
            }
            Err(error) => return Err(failure(&format!("cannot read {}: {error}", path.display()))),
        };
        skills.push(InstalledSkill {
            name: name.into(),
            path: path.display().to_string(),
            action,
        });
    }
    Ok(Success::new(Installed {
        target: params.target,
        scope: params.scope,
        skills,
    }))
}

fn hash(text: &str) -> String {
    digest(&SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The skill as written to disk, ending with the hash of its text.
pub fn stamp(content: &str) -> String {
    format!("{content}\n{STAMP}{} -->\n", hash(content))
}

/// Whether a file still holds exactly the text this command once wrote.
fn unedited(existing: &str) -> bool {
    existing
        .strip_suffix(" -->\n")
        .and_then(|rest| rest.rsplit_once(STAMP))
        .and_then(|(body, recorded)| Some((body.strip_suffix('\n')?, recorded)))
        .is_some_and(|(body, recorded)| hash(body) == recorded)
}

fn write(path: &Path, content: &str) -> Result<(), CliError> {
    let error = |error: io::Error| failure(&format!("cannot write {}: {error}", path.display()));
    fs::create_dir_all(path.parent().expect("skill folder")).map_err(error)?;
    fs::write(path, content).map_err(error)
}

fn failure(message: &str) -> CliError {
    CliError::new(Category::Io, "AGENT_INSTALL", message)
}
