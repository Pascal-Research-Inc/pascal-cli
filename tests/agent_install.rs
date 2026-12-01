//! `pascal agent install` writes the built-in skills, updates its own unedited
//! copies, and keeps files edited since unless --force is passed.

use std::fs;
use std::path::Path;
use std::process::Command;

use pascal_cli::agent::{SKILLS, stamp};
use serde_json::Value;

fn install(dir: &Path, home: &Path, args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_pascal"))
        .args(["agent", "install"])
        .args(args)
        .args(["-o", "json"])
        .env("HOME", home)
        .current_dir(dir)
        .output()
        .expect("CLI");
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("JSON")
}

fn actions(value: &Value) -> Vec<&str> {
    value["data"]["skills"]
        .as_array()
        .expect("skills")
        .iter()
        .map(|skill| skill["action"].as_str().expect("action"))
        .collect()
}

#[test]
fn installs_update_unedited_copies_and_keep_local_edits() {
    let home = tempfile::tempdir().expect("home");
    let work = tempfile::tempdir().expect("project");
    let first = install(work.path(), home.path(), &["--target", "claude"]);
    assert_eq!(actions(&first), ["installed", "installed"]);
    let skills = home.path().join(".claude/skills");
    for (index, (name, content)) in SKILLS.iter().enumerate() {
        let path = skills.join(name).join("SKILL.md");
        assert_eq!(
            first["data"]["skills"][index]["path"],
            path.display().to_string()
        );
        assert_eq!(fs::read_to_string(&path).expect("skill"), stamp(content));
    }
    assert_eq!(
        actions(&install(work.path(), home.path(), &["--target", "claude"])),
        ["unchanged", "unchanged"]
    );

    // An unedited copy from an older version is replaced.
    let core = skills.join("pascal/SKILL.md");
    fs::write(&core, stamp("---\nname: pascal\ndescription: old\n---\n")).expect("old copy");
    assert_eq!(
        actions(&install(work.path(), home.path(), &["--target", "claude"])),
        ["updated", "unchanged"]
    );
    assert_eq!(
        fs::read_to_string(&core).expect("skill"),
        stamp(SKILLS[0].1)
    );

    // An edited copy is kept until --force.
    let edited = format!("{}\nMy own note.\n", stamp(SKILLS[0].1));
    fs::write(&core, &edited).expect("edit");
    assert_eq!(
        actions(&install(work.path(), home.path(), &["--target", "claude"])),
        ["kept_local_edits", "unchanged"]
    );
    assert_eq!(fs::read_to_string(&core).expect("skill"), edited);
    assert_eq!(
        actions(&install(
            work.path(),
            home.path(),
            &["--target", "claude", "--force"]
        )),
        ["updated", "unchanged"]
    );
    assert_eq!(
        fs::read_to_string(&core).expect("skill"),
        stamp(SKILLS[0].1)
    );
}

#[test]
fn each_target_and_scope_uses_its_hosts_skills_folder() {
    let home = tempfile::tempdir().expect("home");
    let work = tempfile::tempdir().expect("project");
    for (args, root) in [
        (
            &["--target", "codex"][..],
            home.path().join(".agents/skills"),
        ),
        (
            &["--target", "claude", "--scope", "project"],
            work.path().join(".claude/skills"),
        ),
        (
            &["--target", "codex", "--scope", "project"],
            work.path().join(".agents/skills"),
        ),
    ] {
        let value = install(work.path(), home.path(), args);
        assert_eq!(actions(&value), ["installed", "installed"], "{args:?}");
        for (name, content) in SKILLS {
            let path = root.join(name).join("SKILL.md");
            assert_eq!(fs::read_to_string(&path).expect("skill"), stamp(content));
        }
    }
}
