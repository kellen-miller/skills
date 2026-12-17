use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_yaml_ng::{Mapping as YamlMapping, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::{env, fs};

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub dependencies: Vec<Dependency>,
    pub durable_roots: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    pub id: String,
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub path: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub sparse: Vec<String>,
    pub selection: Selection,
    pub claude: bool,
    pub router: Option<Router>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub mode: String,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub include: Vec<Mapping>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub roots: Vec<DiscoveryRoot>,
}

/// One directory whose child skill folders are all installed.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoveryRoot {
    pub path: String,
    /// Prepended to each folder name to form the destination.
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub prefix: String,
    /// Folder names under `path` to skip.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Mapping {
    pub source: String,
    pub destination: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Router {
    pub name: String,
    /// Empty for a router `skillctl` added itself; the sync fills it in.
    pub description: String,
    /// The router applies only when the dependency selects more skills than this.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub after: Option<u32>,
}

/// Skills a discovery dependency may install directly before `skillctl` routes it.
const DEFAULT_ROUTER_AFTER: u32 = 5;

/// Validate both manifests before acquiring repositories or publishing output.
///
/// # Errors
///
/// Returns an error when either manifest is invalid, unreadable, or conflicts with
/// authored skills or another dependency's destinations.
pub fn load_manifest(root: &Path) -> Result<Manifest> {
    let base = read_manifest_mapping(
        &root.join("deps.yaml"),
        &["version", "defaults", "dependencies"],
        &["version", "dependencies"],
    )?;
    ensure!(version_one(&base["version"]), "deps.yaml version must be 1");
    let overlay_path = root.join("deps.local.yaml");
    let overlay = if overlay_path
        .try_exists()
        .context("cannot read deps.local.yaml")?
    {
        let overlay = read_manifest_mapping(
            &overlay_path,
            &["version", "defaults", "add", "extend", "remove"],
            &["version"],
        )?;
        ensure!(
            version_one(&overlay["version"]),
            "deps.local.yaml version must be 1"
        );
        Some(overlay)
    } else {
        None
    };

    // The overlay's default wins, so one machine can change the threshold for every dependency.
    let mut router_after = Some(DEFAULT_ROUTER_AFTER);
    for (name, mapping) in [
        ("deps.yaml", Some(&base)),
        ("deps.local.yaml", overlay.as_ref()),
    ] {
        if let Some(raw) = mapping.and_then(|mapping| mapping.get("defaults")) {
            let context = format!("{name}.defaults");
            let defaults = manifest_mapping(raw, &context, &["router_after"], &[])?;
            if let Some(raw) = defaults.get("router_after") {
                router_after = normalize_router_after(raw, &format!("{context}.router_after"))?;
            }
        }
    }

    let raw = base["dependencies"]
        .as_sequence()
        .context("deps.yaml dependencies must be a list")?;
    let mut manifest = Manifest::default();
    let mut base_ids = HashSet::new();
    for (index, raw) in raw.iter().enumerate() {
        let dependency = normalize_dependency(
            raw,
            &format!("deps.yaml.dependencies[{index}]"),
            true,
            router_after,
        )?;
        ensure!(
            base_ids.insert(dependency.id.clone()),
            "deps.yaml contains duplicate dependency IDs"
        );
        manifest.dependencies.push(dependency);
    }

    if let Some(overlay) = &overlay {
        apply_overlay(overlay, &mut manifest, &base_ids, router_after)?;
    }

    collect_authored_roots(root, &mut manifest)?;
    validate_destinations(&manifest)?;
    Ok(manifest)
}

struct OverlaySections {
    additions: Vec<Value>,
    extensions: Vec<Value>,
    removals: Vec<Value>,
}

fn apply_overlay(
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

fn collect_authored_roots(root: &Path, manifest: &mut Manifest) -> Result<()> {
    for entry in fs::read_dir(root).context("cannot read authored skills")? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != "_managed" && entry.path().is_dir() && entry.path().join("SKILL.md").is_file() {
            manifest.durable_roots.push(name);
        }
    }

    manifest.durable_roots.sort();
    Ok(())
}

fn validate_destinations(manifest: &Manifest) -> Result<()> {
    let mut owners = HashMap::new();
    for dependency in &manifest.dependencies {
        for destination in top_level_names(dependency) {
            ensure!(
                !manifest.durable_roots.contains(&destination),
                "managed destination {destination} collides with an authored skill"
            );
            if let Some(owner) = owners.insert(destination.clone(), &dependency.id) {
                bail!(
                    "duplicate destination {destination} in {owner} and {}",
                    dependency.id
                );
            }
        }
    }

    Ok(())
}

fn read_manifest_mapping(path: &Path, allowed: &[&str], required: &[&str]) -> Result<YamlMapping> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let data = fs::read_to_string(path).with_context(|| format!("cannot read {name}"))?;
    let data = legacy_yaml_booleans(&data).with_context(|| format!("cannot read {name}"))?;
    let mut documents = serde_yaml_ng::Deserializer::from_str(&data);
    let raw = match documents.next() {
        Some(document) => {
            Value::deserialize(document).with_context(|| format!("cannot read {name}"))?
        }
        None => Value::Null,
    };
    ensure!(
        documents.next().is_none(),
        "cannot read {name}: expected a single document"
    );
    Ok(manifest_mapping(&raw, &name, allowed, required)?.clone())
}

fn manifest_mapping<'a>(
    raw: &'a Value,
    context: &str,
    allowed: &[&str],
    required: &[&str],
) -> Result<&'a YamlMapping> {
    let mapping = raw
        .as_mapping()
        .with_context(|| format!("{context} must be a mapping"))?;
    let mut unknown = BTreeSet::new();
    for key in mapping.keys() {
        let key = key
            .as_str()
            .with_context(|| format!("{context} must use string keys"))?;
        if !allowed.contains(&key) {
            unknown.insert(key);
        }
    }

    ensure!(
        unknown.is_empty(),
        "{context} has unknown keys: {}",
        unknown.into_iter().collect::<Vec<_>>().join(", ")
    );
    let missing: BTreeSet<_> = required
        .iter()
        .filter(|key| !mapping.contains_key(**key))
        .copied()
        .collect();
    ensure!(
        missing.is_empty(),
        "{context} is missing keys: {}",
        missing.into_iter().collect::<Vec<_>>().join(", ")
    );
    Ok(mapping)
}

fn version_one(value: &Value) -> bool {
    value.as_bool() == Some(true) || value.as_f64() == Some(1.0)
}

/// Validate a single safe skill or destination directory name.
///
/// # Errors
///
/// Returns an error when the name is empty, reserved, hidden, or contains a path
/// separator or NUL byte.
pub fn safe_name(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value != "_managed"
            && !value.starts_with('.')
            && !value.contains(['/', '\\', '\0']),
        "must be a safe directory name"
    );
    Ok(())
}

fn normalized_name(raw: &Value, context: &str) -> Result<String> {
    let value = raw
        .as_str()
        .with_context(|| format!("{context} must be a safe directory name"))?;
    safe_name(value).with_context(|| format!("{context} must be a safe directory name"))?;
    Ok(value.to_owned())
}

fn safe_repo_path(raw: &Value, context: &str, allow_dot: bool) -> Result<String> {
    let value = raw
        .as_str()
        .filter(|value| !value.is_empty() && !value.contains(['\0', '\\']))
        .with_context(|| format!("{context} must be a non-empty POSIX path"))?;
    ensure!(
        !value.starts_with('/') && !value.split('/').any(|part| part.is_empty() || part == ".."),
        "{context} must stay inside the repository"
    );
    if value == "." {
        ensure!(allow_dot, "{context} cannot be .");
    } else {
        ensure!(
            !value.split('/').any(|part| part == "."),
            "{context} must be normalized"
        );
    }

    Ok(value.to_owned())
}

fn unique_manifest_strings(raw: &Value, context: &str, paths: bool) -> Result<Vec<String>> {
    let values = raw
        .as_sequence()
        .filter(|values| values.iter().all(Value::is_string))
        .with_context(|| format!("{context} must be a list of strings"))?;
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for value in values {
        let normalized = if paths {
            safe_repo_path(value, &format!("{context} entry"), false)?
        } else {
            normalized_name(value, &format!("{context} entry"))?
        };
        ensure!(
            seen.insert(normalized.clone()),
            "{context} contains duplicates"
        );
        result.push(normalized);
    }

    Ok(result)
}

fn beneath_sparse(path: &str, prefixes: &[String]) -> bool {
    prefixes
        .iter()
        .any(|prefix| prefix == "." || path == prefix || path.starts_with(&format!("{prefix}/")))
}

fn normalize_include(raw: &Value, context: &str) -> Result<Vec<Mapping>> {
    let values = raw
        .as_sequence()
        .filter(|values| !values.is_empty())
        .with_context(|| format!("{context} must be a non-empty list"))?;
    let mut result = Vec::new();
    let mut pairs = HashSet::new();
    let mut destinations = HashSet::new();
    for (index, raw) in values.iter().enumerate() {
        let context = format!("{context}[{index}]");
        let item = manifest_mapping(
            raw,
            &context,
            &["source", "destination"],
            &["source", "destination"],
        )?;
        let mapping = Mapping {
            source: safe_repo_path(&item["source"], &format!("{context}.source"), true)?,
            destination: normalized_name(&item["destination"], &format!("{context}.destination"))?,
        };
        ensure!(
            pairs.insert(mapping.clone()),
            "{context} contains duplicate mappings"
        );
        ensure!(
            destinations.insert(mapping.destination.clone()),
            "{context} contains duplicate destinations"
        );
        result.push(mapping);
    }

    Ok(result)
}

/// Read a routing threshold: a count of at least 1, or `false` for never.
fn normalize_router_after(raw: &Value, context: &str) -> Result<Option<u32>> {
    if raw.as_bool() == Some(false) {
        return Ok(None);
    }

    raw.as_u64()
        .and_then(|after| u32::try_from(after).ok())
        .filter(|after| *after >= 1)
        .map(Some)
        .with_context(|| format!("{context} must be a positive integer or false"))
}

fn normalize_dependency(
    raw: &Value,
    context: &str,
    base: bool,
    default_router_after: Option<u32>,
) -> Result<Dependency> {
    let item = manifest_mapping(
        raw,
        context,
        &[
            "id",
            "url",
            "path",
            "ref",
            "sparse",
            "selection",
            "claude",
            "router",
            "router_after",
        ],
        &["id", "selection"],
    )?;
    let mut dependency = Dependency {
        id: normalized_name(&item["id"], &format!("{context}.id"))?,
        claude: true,
        ..Dependency::default()
    };
    match (item.get("url"), item.get("path")) {
        (Some(url), None) => {
            dependency.url = url
                .as_str()
                .with_context(|| format!("{context}.url must be a string"))?
                .to_owned();
            if base {
                ensure!(
                    dependency.url.starts_with("https://github.com/")
                        && dependency.url.ends_with(".git"),
                    "{context}.url must be an HTTPS GitHub URL"
                );
            } else {
                ensure!(
                    ["https://", "ssh://", "git@"]
                        .iter()
                        .any(|prefix| dependency.url.starts_with(prefix)),
                    "{context}.url must use HTTPS or SSH"
                );
            }
        }
        (None, Some(path)) => {
            // A local directory is machine-specific, so only the ignored overlay may name one.
            ensure!(!base, "{context}.path is only allowed in deps.local.yaml");
            ensure!(
                !item.contains_key("ref") && !item.contains_key("sparse"),
                "{context}.path cannot be combined with ref or sparse"
            );
            let path = path
                .as_str()
                .filter(|path| !path.is_empty() && !path.contains('\0'))
                .with_context(|| format!("{context}.path must be a non-empty string"))?;
            let path = match path.strip_prefix("~/") {
                Some(relative) => env::home_dir()
                    .context("cannot determine home directory")?
                    .join(relative),
                None => PathBuf::from(path),
            };
            ensure!(
                path.is_absolute(),
                "{context}.path must be absolute or start with ~/"
            );
            dependency.path = path
                .to_str()
                .with_context(|| format!("{context}.path must be UTF-8"))?
                .to_owned();
        }
        _ => bail!("{context} must set exactly one of url or path"),
    }

    if let Some(reference) = item.get("ref").filter(|value| !value.is_null()) {
        dependency.reference = reference
            .as_str()
            .filter(|value| !value.is_empty())
            .with_context(|| format!("{context}.ref must be a non-empty string"))?
            .to_owned();
    }

    if let Some(sparse) = item.get("sparse").filter(|value| !value.is_null()) {
        dependency.sparse = unique_manifest_strings(sparse, &format!("{context}.sparse"), true)?;
        ensure!(
            !dependency.sparse.is_empty(),
            "{context}.sparse must not be empty"
        );
    }

    if let Some(claude) = item.get("claude") {
        dependency.claude = claude
            .as_bool()
            .with_context(|| format!("{context}.claude must be a boolean"))?;
    }

    if let Some(raw_router) = item.get("router").filter(|value| !value.is_null()) {
        let router = manifest_mapping(
            raw_router,
            &format!("{context}.router"),
            &["name", "description", "after"],
            &["name", "description"],
        )?;
        let description = router["description"]
            .as_str()
            .filter(|description| !description.trim().is_empty())
            .with_context(|| format!("{context}.router.description must be a string"))?;
        dependency.router = Some(Router {
            name: normalized_name(&router["name"], &format!("{context}.router.name"))?,
            description: description.split_whitespace().collect::<Vec<_>>().join(" "),
            after: match router.get("after") {
                Some(raw) => Some(
                    raw.as_u64()
                        .and_then(|after| u32::try_from(after).ok())
                        .filter(|after| *after >= 1)
                        .with_context(|| {
                            format!("{context}.router.after must be a positive integer")
                        })?,
                ),
                None => None,
            },
        });
    }

    dependency.selection = normalize_selection(&item["selection"], context, &dependency.sparse)?;
    let discovers_unrouted =
        dependency.selection.mode == "discovery" && dependency.router.is_none();
    let router_after = match item.get("router_after") {
        Some(raw) => {
            ensure!(
                discovers_unrouted,
                "{context}.router_after needs discovery selection and no router block; use router.after"
            );
            normalize_router_after(raw, &format!("{context}.router_after"))?
        }
        None => default_router_after,
    };
    // Discovery can grow without a manifest change, so it gets a router once it passes the
    // threshold. The empty description marks it as generated.
    if discovers_unrouted && let Some(after) = router_after {
        dependency.router = Some(Router {
            name: dependency.id.clone(),
            description: String::new(),
            after: Some(after),
        });
    }

    Ok(dependency)
}

fn normalize_selection(raw: &Value, context: &str, sparse: &[String]) -> Result<Selection> {
    let mapping = raw
        .as_mapping()
        .with_context(|| format!("{context}.selection must be a mapping"))?;
    let mode = mapping
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut selection = Selection {
        mode: mode.to_owned(),
        ..Selection::default()
    };
    match mode {
        "explicit" => {
            manifest_mapping(
                raw,
                &format!("{context}.selection"),
                &["mode", "include"],
                &["mode", "include"],
            )?;
            selection.include =
                normalize_include(&mapping["include"], &format!("{context}.selection.include"))?;
            for item in &selection.include {
                ensure!(
                    sparse.is_empty() || beneath_sparse(&item.source, sparse),
                    "{context} source {} is outside sparse paths",
                    item.source
                );
            }
        }
        "discovery" => {
            let context = format!("{context}.selection");
            manifest_mapping(
                raw,
                &context,
                &["mode", "root", "roots", "prefix", "exclude"],
                &["mode"],
            )?;
            // `root` with sibling `prefix` and `exclude` is shorthand for a one-entry `roots`.
            let raw_roots = match (mapping.get("root"), mapping.get("roots")) {
                (Some(path), None) => vec![(context.clone(), path, mapping)],
                (None, Some(roots)) => {
                    ensure!(
                        !mapping.contains_key("prefix") && !mapping.contains_key("exclude"),
                        "{context}.roots entries set their own prefix and exclude"
                    );
                    let roots = roots
                        .as_sequence()
                        .filter(|roots| !roots.is_empty())
                        .with_context(|| format!("{context}.roots must be a non-empty list"))?;
                    let mut raw_roots = Vec::new();
                    for (index, raw_root) in roots.iter().enumerate() {
                        let context = format!("{context}.roots[{index}]");
                        let root = manifest_mapping(
                            raw_root,
                            &context,
                            &["path", "prefix", "exclude"],
                            &["path"],
                        )?;
                        raw_roots.push((context, &root["path"], root));
                    }

                    raw_roots
                }
                _ => bail!("{context} must set exactly one of root or roots"),
            };
            for (context, path, root) in raw_roots {
                let mut discovery_root = DiscoveryRoot {
                    path: safe_repo_path(path, &format!("{context} root path"), true)?,
                    ..DiscoveryRoot::default()
                };
                if let Some(prefix) = root.get("prefix") {
                    let prefix = prefix
                        .as_str()
                        .filter(|prefix| !prefix.is_empty())
                        .with_context(|| format!("{context}.prefix must be a non-empty string"))?;
                    safe_name(prefix).with_context(|| {
                        format!("{context}.prefix must be a safe directory name prefix")
                    })?;
                    prefix.clone_into(&mut discovery_root.prefix);
                }

                if let Some(exclude) = root.get("exclude") {
                    discovery_root.exclude =
                        unique_manifest_strings(exclude, &format!("{context}.exclude"), false)?;
                }

                ensure!(
                    sparse.is_empty() || beneath_sparse(&discovery_root.path, sparse),
                    "{context} discovery root {} is outside sparse paths",
                    discovery_root.path
                );
                ensure!(
                    selection
                        .roots
                        .iter()
                        .all(|existing| existing.path != discovery_root.path),
                    "{context} repeats discovery root {}",
                    discovery_root.path
                );
                selection.roots.push(discovery_root);
            }
        }
        _ => bail!("{context}.selection.mode must be explicit or discovery"),
    }

    Ok(selection)
}

/// Every top-level folder the dependency may install, known before its repository is read.
fn top_level_names(dependency: &Dependency) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(router) = &dependency.router {
        names.push(router.name.clone());
        // A router with a threshold may not apply, leaving the skills at the top level.
        if router.after.is_none() {
            return names;
        }
    }

    names.extend(
        dependency
            .selection
            .include
            .iter()
            .map(|mapping| mapping.destination.clone()),
    );
    names
}

/// Preserve YAML 1.1 booleans without coercing quoted or explicitly tagged strings.
fn legacy_yaml_booleans(source: &str) -> Result<String> {
    use yaml_rust2::parser::{Event, Parser};
    use yaml_rust2::scanner::TScalarStyle;

    let mut parser = Parser::new_from_str(source);
    let byte_offsets: Vec<_> = source
        .char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(source.len()))
        .collect();
    let mut replacements = Vec::new();
    loop {
        let (event, marker) = parser.next_token()?;
        match event {
            Event::Scalar(value, TScalarStyle::Plain, _, None) => {
                let replacement = match value.as_str() {
                    "yes" | "Yes" | "YES" | "on" | "On" | "ON" => "true",
                    "no" | "No" | "NO" | "off" | "Off" | "OFF" => "false",
                    _ => continue,
                };
                let offset = byte_offsets[marker.index()];
                ensure!(
                    source[offset..].starts_with(&value),
                    "invalid legacy YAML scalar position"
                );
                replacements.push((offset, value.len(), replacement));
            }
            Event::StreamEnd => break,
            _ => {}
        }
    }

    let mut normalized = source.to_owned();
    for (offset, length, replacement) in replacements.into_iter().rev() {
        normalized.replace_range(offset..offset + length, replacement);
    }

    Ok(normalized)
}
