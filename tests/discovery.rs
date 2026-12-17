#![cfg(unix)]

mod sync_fixture;

use anyhow::Result;
use serde_json::json;
use std::fs;
use sync_fixture::{Fixture, absent, success, write};

#[test]
fn discovery_follows_renames_and_dependency_removal() -> Result<()> {
    let mut f = Fixture::new()?;
    f.dependency["selection"] = json!({"mode": "discovery", "root": "skills"});
    f.manifest()?;
    f.sync()?;
    fs::rename(f.source.join("skills/alpha"), f.source.join("skills/beta")).unwrap();
    f.commit()?;
    f.sync()?;
    absent(f.root.join("_managed/alpha"))?;
    assert!(f.root.join("_managed/beta/SKILL.md").is_file());
    write(f.root.join("deps.yaml"), "version: 1\ndependencies: []\n")?;
    f.sync()?;
    assert_eq!(fs::read_dir(f.root.join("_managed")).unwrap().count(), 0);
    assert!(f.lock()?["dependencies"].as_array().unwrap().is_empty());

    Ok(())
}

#[test]
fn discovery_installs_every_root_with_its_prefix_and_rejects_collisions() -> Result<()> {
    let mut f = Fixture::new()?;
    write(
        f.source.join("apps/ui/skills/alpha/SKILL.md"),
        "---\nname: alpha\n---\n",
    )?;
    write(
        f.source.join("apps/ui/skills/skipped/SKILL.md"),
        "---\nname: skipped\n---\n",
    )?;
    f.commit()?;
    f.dependency["selection"] = json!({"mode": "discovery", "roots": [
        {"path": "skills"},
        {"path": "apps/ui/skills", "prefix": "ui-", "exclude": ["skipped"]}
    ]});
    f.manifest()?;
    f.sync()?;
    assert!(f.root.join("_managed/alpha/SKILL.md").is_file());
    assert!(
        fs::read_to_string(f.root.join("_managed/ui-alpha/SKILL.md"))
            .unwrap()
            .contains("name: ui-alpha")
    );
    absent(f.root.join("_managed/ui-skipped"))?;

    f.dependency["selection"]["roots"][1]
        .as_object_mut()
        .unwrap()
        .remove("prefix");
    f.manifest()?;
    let output = f.run("sync", &[])?;
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("discovers duplicate destination alpha in apps/ui/skills")
    );

    Ok(())
}

#[test]
fn discovery_is_routed_past_its_threshold_and_described() -> Result<()> {
    let mut f = Fixture::new()?;
    f.dependency["selection"] = json!({"mode": "discovery", "root": "skills"});
    f.dependency["router_after"] = json!(1);
    f.manifest()?;
    assert!(!f.sync()?.contains("NOTE"));
    assert!(f.installed().is_file());

    write(
        f.source.join("skills/beta/SKILL.md"),
        "---\nname: beta\ndescription: Second fixture skill.\n---\n",
    )?;
    f.commit()?;
    assert!(
        f.sync()?
            .contains("NOTE example: router description is missing")
    );
    absent(f.root.join("_managed/alpha"))?;
    assert!(
        f.root
            .join("_managed/example/skills/beta/GUIDE.md")
            .is_file()
    );
    let router = f.root.join("_managed/example/SKILL.md");
    assert!(
        fs::read_to_string(&router)
            .unwrap()
            .contains("Use for example: alpha, beta.")
    );

    let describe = "cat >/dev/null; echo '  \"Use for   fixture things.\"  '";
    let output = f.run("sync", &["--describe-command", describe])?;
    success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("DESCRIBE example"));
    assert!(
        fs::read_to_string(&router)
            .unwrap()
            .contains("Use for fixture things.")
    );
    assert!(
        fs::read_to_string(f.root.join("router-descriptions.local.yaml"))
            .unwrap()
            .contains("Use for fixture things.")
    );

    // A published description for an older skill set loses to this machine's current one.
    write(
        f.root.join("router-descriptions.yaml"),
        "version: 1\ndescriptions:\n  example:\n    skills: stale\n    description: Use for published things.\n",
    )?;

    // The same skill set reuses the stored description without running the command.
    let output = f.run("sync", &["--describe-command", "exit 1"])?;
    success(&output);
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!stdout.contains("WARN") && !stdout.contains("NOTE"));

    // A failing command keeps the older description when the skill set changes.
    write(
        f.source.join("skills/gamma/SKILL.md"),
        "---\nname: gamma\n---\n",
    )?;
    f.commit()?;
    let output = f.run("sync", &["--describe-command", "echo broken >&2; exit 1"])?;
    success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("WARN example:"));
    assert!(
        f.root
            .join("_managed/example/skills/gamma/GUIDE.md")
            .is_file()
    );
    assert!(
        fs::read_to_string(&router)
            .unwrap()
            .contains("Use for fixture things.")
    );

    // Publishing writes the committed file and refuses a checkout with a local overlay.
    fs::remove_file(f.root.join("router-descriptions.local.yaml")).unwrap();
    let publish = [
        "--publish-descriptions",
        "--describe-command",
        "echo Use for published fixture things.",
    ];
    success(&f.run("sync", &publish)?);
    absent(f.root.join("router-descriptions.local.yaml"))?;
    assert!(
        fs::read_to_string(f.root.join("router-descriptions.yaml"))
            .unwrap()
            .contains("Use for published fixture things.")
    );
    assert!(
        fs::read_to_string(&router)
            .unwrap()
            .contains("Use for published fixture things.")
    );
    write(f.root.join("deps.local.yaml"), "version: 1\n")?;
    let output = f.run("sync", &publish)?;
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("deps.local.yaml"));

    Ok(())
}

#[test]
fn overlay_describe_command_runs_without_the_flag() -> Result<()> {
    let mut f = Fixture::new()?;
    f.dependency["selection"] = json!({"mode": "discovery", "root": "skills"});
    f.dependency["router_after"] = json!(1);
    f.manifest()?;
    write(
        f.source.join("skills/beta/SKILL.md"),
        "---\nname: beta\n---\n",
    )?;
    f.commit()?;
    write(
        f.root.join("deps.local.yaml"),
        "version: 1\ndefaults:\n  describe_command: echo Use for overlay things.\n",
    )?;
    let router = f.root.join("_managed/example/SKILL.md");
    assert!(f.sync()?.contains("DESCRIBE example"));
    assert!(
        fs::read_to_string(&router)
            .unwrap()
            .contains("Use for overlay things.")
    );

    // The flag wins over the overlay.
    fs::remove_file(f.root.join("router-descriptions.local.yaml")).unwrap();
    success(&f.run("sync", &["--describe-command", "echo Use for flag things."])?);
    assert!(
        fs::read_to_string(&router)
            .unwrap()
            .contains("Use for flag things.")
    );

    Ok(())
}

#[test]
fn hidden_discovery_dependency_without_router_stays_out_of_claude() -> Result<()> {
    let mut f = Fixture::new()?;
    f.dependency["selection"] = json!({"mode": "discovery", "root": "skills", "prefix": "x-"});
    f.dependency["claude"] = json!(false);
    f.manifest()?;
    f.sync()?;
    assert!(f.root.join("_managed/x-alpha/SKILL.md").is_file());
    f.claude(&[])?;
    absent(f.target.join("x-alpha"))?;
    f.dependency["claude"] = json!(true);
    f.manifest()?;
    f.claude(&[])?;
    assert!(f.target.join("x-alpha/SKILL.md").is_file());

    Ok(())
}
