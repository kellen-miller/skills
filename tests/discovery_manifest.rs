use anyhow::Result;
use serde_json::{Value, json};
use skillctl::manifest::load_manifest;
use std::fs;
use tempfile::TempDir;

const URL: &str = "https://github.com/example/example.git";

fn checkout(dependencies: &Value) -> Result<TempDir> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("deps.yaml"),
        json!({"version":1, "dependencies":dependencies}).to_string(),
    )?;
    Ok(root)
}

#[test]
fn discovery_roots_carry_their_own_prefix_and_exclude() -> Result<()> {
    let mut dep = json!({"id":"example", "url":URL});
    dep["selection"] = json!({"mode":"discovery","roots":[
        {"path":"apps/one/skills","prefix":"one-","exclude":["skip"]},
        {"path":"apps/two/skills"}
    ]});
    let root = checkout(&json!([dep]))?;
    let roots = load_manifest(root.path())?.dependencies[0]
        .selection
        .roots
        .clone();
    assert_eq!(roots.len(), 2);
    assert_eq!(roots[0].path, "apps/one/skills");
    assert_eq!(roots[0].prefix, "one-");
    assert_eq!(roots[0].exclude, ["skip"]);
    assert_eq!(roots[1].path, "apps/two/skills");
    assert!(roots[1].prefix.is_empty());
    assert!(roots[1].exclude.is_empty());

    Ok(())
}

#[test]
fn discovery_without_a_router_gets_one_past_the_threshold() -> Result<()> {
    let discovery = |id: &str, extra: Value| {
        let mut dep = json!({"id":id, "url":URL, "selection":{"mode":"discovery","root":"skills"}});
        dep.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        dep
    };
    let dependencies = json!([
        discovery("inherits", json!({})),
        discovery("own", json!({"router_after": 2})),
        discovery("never", json!({"router_after": false})),
        discovery(
            "written",
            json!({"router":{"name":"vendor","description":"Use for work.","after":3}})
        ),
        json!({"id":"explicit", "url":URL, "selection":{"mode":"explicit","include":[{"source":"skills/alpha","destination":"alpha"}]}})
    ]);
    let root = checkout(&dependencies)?;
    let manifest = load_manifest(root.path())?;
    let routers: Vec<_> = manifest
        .dependencies
        .iter()
        .map(|dependency| {
            dependency.router.as_ref().map(|router| {
                (
                    router.name.as_str(),
                    router.description.as_str(),
                    router.after,
                )
            })
        })
        .collect();
    assert_eq!(
        routers,
        [
            Some(("inherits", "", Some(5))),
            Some(("own", "", Some(2))),
            None,
            Some(("vendor", "Use for work.", Some(3))),
            None,
        ]
    );

    let mut manifest =
        json!({"version":1, "defaults":{"router_after":9}, "dependencies":dependencies});
    fs::write(root.path().join("deps.yaml"), manifest.to_string())?;
    assert_eq!(
        load_manifest(root.path())?.dependencies[0]
            .router
            .as_ref()
            .unwrap()
            .after,
        Some(9)
    );
    fs::write(
        root.path().join("deps.local.yaml"),
        json!({"version":1, "defaults":{"router_after":false}}).to_string(),
    )?;
    let overridden = load_manifest(root.path())?;
    assert!(overridden.dependencies[0].router.is_none());
    assert_eq!(
        overridden.dependencies[1].router.as_ref().unwrap().after,
        Some(2)
    );
    fs::remove_file(root.path().join("deps.local.yaml"))?;

    // Only the overlay may name a describe command.
    fs::write(
        root.path().join("deps.local.yaml"),
        json!({"version":1, "defaults":{"describe_command":" model-cli "}}).to_string(),
    )?;
    assert_eq!(
        load_manifest(root.path())?.describe_command.as_deref(),
        Some("model-cli")
    );
    fs::write(
        root.path().join("deps.local.yaml"),
        json!({"version":1, "defaults":{"describe_command":" "}}).to_string(),
    )?;
    assert!(
        load_manifest(root.path())
            .unwrap_err()
            .to_string()
            .contains("must be a command")
    );
    fs::remove_file(root.path().join("deps.local.yaml"))?;

    for (defaults, expected) in [
        (json!({"router_after":0}), "positive integer or false"),
        (json!({"router_after":true}), "positive integer or false"),
        (json!({"other":1}), "unknown keys"),
        (json!({"describe_command":"model-cli"}), "unknown keys"),
    ] {
        manifest["defaults"] = defaults;
        fs::write(root.path().join("deps.yaml"), manifest.to_string())?;
        assert!(
            load_manifest(root.path())
                .unwrap_err()
                .to_string()
                .contains(expected)
        );
    }

    for (dep, expected) in [
        (
            discovery(
                "a",
                json!({"router_after":2,"router":{"name":"vendor","description":"Use."}}),
            ),
            "use router.after",
        ),
        (
            json!({"id":"a", "url":URL, "router_after":2, "selection":{"mode":"explicit","include":[{"source":"skills/alpha","destination":"alpha"}]}}),
            "use router.after",
        ),
        (
            discovery(
                "a",
                json!({"router":{"name":"vendor","description":"Use.","after":0}}),
            ),
            "router.after must be a positive integer",
        ),
    ] {
        let root = checkout(&json!([dep]))?;
        assert!(
            load_manifest(root.path())
                .unwrap_err()
                .to_string()
                .contains(expected)
        );
    }

    Ok(())
}
