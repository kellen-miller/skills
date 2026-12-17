use super::{
    Manifest, beneath_sparse, manifest_mapping, normalize_dependency, normalize_include,
    normalized_name,
};
use anyhow::{Context, Result, ensure};
use serde_yaml_ng::{Mapping as YamlMapping, Value};
use std::collections::{HashMap, HashSet};

struct OverlaySections {
    additions: Vec<Value>,
    extensions: Vec<Value>,
    removals: Vec<Value>,
}

pub(super) fn apply_overlay(
    overlay: &YamlMapping,
    manifest: &mut Manifest,
    base_ids: &HashSet<String>,
    router_after: Option<u32>,
) -> Result<()> {
    let sections = overlay_sections(overlay)?;
    add_dependencies(manifest, &sections.additions, router_after)?;

    let by_id = manifest
        .dependencies
        .iter()
        .enumerate()
        .map(|(index, dependency)| (dependency.id.clone(), index))
        .collect();
    extend_dependencies(manifest, &by_id, &sections.extensions)?;
    remove_dependencies(manifest, base_ids, &sections.removals)
}

fn overlay_sections(overlay: &YamlMapping) -> Result<OverlaySections> {
    let section = |name: &str, missing_message: &str| -> Result<Vec<Value>> {
        match overlay.get(name) {
            Some(value) => Ok(value
                .as_sequence()
                .with_context(|| missing_message.to_owned())?
                .clone()),
            None => Ok(Vec::new()),
        }
    };

    Ok(OverlaySections {
        additions: section("add", "deps.local.yaml add and extend must be lists")?,
        extensions: section("extend", "deps.local.yaml add and extend must be lists")?,
        removals: section("remove", "deps.local.yaml remove must be a list")?,
    })
}

fn add_dependencies(
    manifest: &mut Manifest,
    additions: &[Value],
    router_after: Option<u32>,
) -> Result<()> {
    let mut ids: HashSet<_> = manifest
        .dependencies
        .iter()
        .map(|dependency| dependency.id.clone())
        .collect();
    for (index, raw) in additions.iter().enumerate() {
        let addition = normalize_dependency(
            raw,
            &format!("deps.local.yaml.add[{index}]"),
            false,
            router_after,
        )?;
        ensure!(
            ids.insert(addition.id.clone()),
            "deps.local.yaml add redefines dependency {}",
            addition.id
        );
        manifest.dependencies.push(addition);
    }

    Ok(())
}

fn extend_dependencies(
    manifest: &mut Manifest,
    by_id: &HashMap<String, usize>,
    extensions: &[Value],
) -> Result<()> {
    for (index, raw) in extensions.iter().enumerate() {
        let context = format!("deps.local.yaml.extend[{index}]");
        let extension = manifest_mapping(raw, &context, &["id", "include"], &["id", "include"])?;
        let id = normalized_name(&extension["id"], &format!("{context}.id"))?;
        let dependency_index = by_id
            .get(&id)
            .with_context(|| format!("deps.local.yaml extend names unknown dependency {id}"))?;
        let dependency = &mut manifest.dependencies[*dependency_index];
        ensure!(
            dependency.selection.mode == "explicit",
            "deps.local.yaml cannot extend discovery dependency {id}"
        );
        let extra = normalize_include(&extension["include"], &format!("{context}.include"))?;
        for mapping in &extra {
            ensure!(
                dependency.sparse.is_empty() || beneath_sparse(&mapping.source, &dependency.sparse),
                "deps.local.yaml source {} is outside {id} sparse paths",
                mapping.source
            );
            ensure!(
                !dependency.selection.include.contains(mapping),
                "deps.local.yaml repeats a mapping for {id}"
            );
            ensure!(
                !dependency
                    .selection
                    .include
                    .iter()
                    .any(|existing| existing.destination == mapping.destination),
                "duplicate destination {} in {id}",
                mapping.destination
            );
        }

        dependency.selection.include.extend(extra);
    }

    Ok(())
}

fn remove_dependencies(
    manifest: &mut Manifest,
    base_ids: &HashSet<String>,
    removals: &[Value],
) -> Result<()> {
    let mut removed = HashSet::new();
    for (index, raw) in removals.iter().enumerate() {
        let id = normalized_name(raw, &format!("deps.local.yaml.remove[{index}]"))?;
        ensure!(
            base_ids.contains(&id),
            "deps.local.yaml remove names unknown base dependency {id}"
        );
        removed.insert(id);
    }

    manifest
        .dependencies
        .retain(|dependency| !removed.contains(&dependency.id));
    Ok(())
}
