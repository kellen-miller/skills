use crate::{
    describe::{
        GeneratedDescription, LOCAL_DESCRIPTIONS, MemberSummary, PUBLISHED_DESCRIPTIONS,
        members_fingerprint, name_based_description, read_generated_descriptions,
        run_describe_command, write_generated_descriptions,
    },
    generation::{route_guides, set_skill_name, skill_summary, write_router},
    git::{acquire_dependency, cache_root, run_git},
    lock::{
        DependencyInput, GenerationInputs, GenerationState, ResolvedDependency, SyncRecord,
        read_sync_lock, render_sync_lock, sync_lock, write_sync_lock,
    },
    manifest::{Dependency, Manifest, Mapping, Router},
    tree::{copy_skill_tree, directory_names, tree_fingerprint, trees_equal},
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};
use tempfile::Builder;
use walkdir::WalkDir;

struct SelectedSkill {
    source: PathBuf,
    relative: PathBuf,
    repository: PathBuf,
    routed: bool,
}

/// How a sync writes descriptions for routers that have none in the manifest.
pub struct Describer {
    /// Shell command that reads a prompt on standard input and prints one sentence.
    pub command: String,
    /// Store new descriptions in the committed file, not the git-ignored one.
    pub publish: bool,
}

/// A router that applies to this sync, with the skills behind it.
struct RoutedCollection {
    router: Router,
    members: Vec<RoutedMember>,
}

struct RoutedMember {
    name: String,
    source: PathBuf,
}

struct PreparedDependency {
    selected: Vec<SelectedSkill>,
    router: Option<RoutedCollection>,
    input: DependencyInput,
    resolved: ResolvedDependency,
}

struct PreparedSync {
    selected: Vec<SelectedSkill>,
    routers: Vec<RoutedCollection>,
    inputs: GenerationInputs,
    resolved: Vec<ResolvedDependency>,
    destinations: BTreeSet<String>,
}

fn acquire_dependencies(dependencies: &[Dependency], cache: &Path) -> Result<Vec<PathBuf>> {
    let next = AtomicUsize::new(0);
    let results: Vec<_> = dependencies.iter().map(|_| Mutex::new(None)).collect();
    thread::scope(|scope| -> Result<()> {
        let mut workers = Vec::new();
        for _ in 0..dependencies.len().min(4) {
            workers.push(
                scope.spawn(|| acquire_dependency_worker(&next, dependencies, cache, &results)),
            );
        }

        for worker in workers {
            worker
                .join()
                .map_err(|_| anyhow!("Git acquisition worker panicked"))??;
        }

        Ok(())
    })?;

    results
        .into_iter()
        .map(|result| {
            result
                .into_inner()
                .map_err(|_| anyhow!("acquisition result lock poisoned"))?
                .context("missing acquisition result")?
        })
        .collect()
}

fn acquire_dependency_worker(
    next: &AtomicUsize,
    dependencies: &[Dependency],
    cache: &Path,
    results: &[Mutex<Option<Result<PathBuf>>>],
) -> Result<()> {
    loop {
        let index = next.fetch_add(1, Ordering::Relaxed);
        let Some(dependency) = dependencies.get(index) else {
            break;
        };
        let result = if dependency.path.is_empty() {
            acquire_dependency(dependency, cache)
        } else {
            // Local sources are read in place; there is nothing to fetch or cache.
            fs::canonicalize(&dependency.path)
                .ok()
                .filter(|path| path.is_dir())
                .with_context(|| {
                    format!(
                        "{} path is not a directory: {}",
                        dependency.id, dependency.path
                    )
                })
        };
        *results[index]
            .lock()
            .map_err(|_| anyhow!("acquisition result lock poisoned"))? = Some(result);
    }

    Ok(())
}

fn prepare_sync(manifest: &Manifest, clones: &[PathBuf]) -> Result<PreparedSync> {
    let mut generator = Sha256::new();
    for (name, content) in [
        ("sync.rs", include_str!("sync.rs")),
        ("manifest.rs", include_str!("manifest.rs")),
        ("manifest/overlay.rs", include_str!("manifest/overlay.rs")),
        ("generation.rs", include_str!("generation.rs")),
        ("tree.rs", include_str!("tree.rs")),
        ("git.rs", include_str!("git.rs")),
        ("lock.rs", include_str!("lock.rs")),
        ("claude.rs", include_str!("claude.rs")),
        ("describe.rs", include_str!("describe.rs")),
        ("lock.json.j2", include_str!("../templates/lock.json.j2")),
        ("router.md.j2", include_str!("../templates/router.md.j2")),
        ("index.md.j2", include_str!("../templates/index.md.j2")),
    ] {
        generator.update(name.as_bytes());
        generator.update(content.len().to_le_bytes());
        generator.update(content.as_bytes());
    }

    let mut inputs = GenerationInputs {
        generator: format!("skillctl-rust:{}", hex::encode(generator.finalize())),
        durable_roots: manifest.durable_roots.clone(),
        dependencies: Vec::new(),
        router_descriptions: BTreeMap::new(),
    };
    inputs.durable_roots.sort();
    let durable: BTreeSet<_> = manifest.durable_roots.iter().cloned().collect();
    let mut prepared = PreparedSync {
        selected: Vec::new(),
        routers: Vec::new(),
        inputs,
        resolved: Vec::new(),
        destinations: BTreeSet::new(),
    };
    for (dependency, clone) in manifest.dependencies.iter().zip(clones) {
        let item = prepare_dependency(dependency, clone, &durable, &mut prepared.destinations)?;
        prepared.selected.extend(item.selected);
        if let Some(router) = item.router {
            prepared.routers.push(router);
        }

        prepared.inputs.dependencies.push(item.input);
        prepared.resolved.push(item.resolved);
    }

    Ok(prepared)
}

fn prepare_dependency(
    dependency: &Dependency,
    clone: &Path,
    durable: &BTreeSet<String>,
    destinations: &mut BTreeSet<String>,
) -> Result<PreparedDependency> {
    let mappings = dependency_mappings(dependency, clone)?;
    // The one routing gate: a router with a threshold applies only past it.
    let router = dependency.router.as_ref().filter(|router| {
        router
            .after
            .is_none_or(|after| mappings.len() > after as usize)
    });
    if let Some(router) = router {
        ensure!(
            !durable.contains(&router.name) && destinations.insert(router.name.clone()),
            "duplicate destination or authored skill collision: {}",
            router.name
        );
    }

    let resolved_clone = fs::canonicalize(clone)?;
    let mut selected = Vec::new();
    let mut paths = Vec::new();
    let mut has_symlinks = false;
    for mapping in &mappings {
        let relative = if let Some(router) = router {
            PathBuf::from(&router.name)
                .join("skills")
                .join(&mapping.destination)
        } else {
            ensure!(
                !durable.contains(&mapping.destination)
                    && destinations.insert(mapping.destination.clone()),
                "duplicate destination or authored skill collision: {}",
                mapping.destination
            );
            PathBuf::from(&mapping.destination)
        };
        let source = clone.join(&mapping.source);
        has_symlinks |=
            inspect_skill_source(dependency, &source, &mapping.source, clone, &resolved_clone)?;
        selected.push(SelectedSkill {
            source,
            relative,
            repository: clone.to_owned(),
            routed: router.is_some(),
        });
        paths.push(mapping.source.clone());
    }

    let routed = router.map(|router| RoutedCollection {
        router: router.clone(),
        members: mappings
            .iter()
            .map(|mapping| RoutedMember {
                name: mapping.destination.clone(),
                source: clone.join(&mapping.source),
            })
            .collect(),
    });
    // Claude installation hides these folders when the dependency sets `claude: false`.
    let installed: Vec<String> = match router {
        Some(router) => vec![router.name.clone()],
        None => mappings
            .iter()
            .map(|mapping| mapping.destination.clone())
            .collect(),
    };
    if dependency.selection.mode == "discovery" {
        paths = dependency
            .selection
            .roots
            .iter()
            .map(|root| root.path.clone())
            .collect();
    }
    if has_symlinks {
        paths = vec![".".to_owned()];
    }

    if !dependency.path.is_empty() {
        let trees = paths
            .iter()
            .map(|path| tree_fingerprint(&clone.join(path)))
            .collect::<Result<Vec<_>>>()?;
        return Ok(PreparedDependency {
            selected,
            router: routed,
            input: DependencyInput {
                config: dependency.clone(),
                trees,
            },
            resolved: ResolvedDependency {
                id: dependency.id.clone(),
                path: dependency.path.clone(),
                destinations: installed,
                ..ResolvedDependency::default()
            },
        });
    }

    let mut args = vec!["rev-parse".to_owned(), "HEAD".to_owned()];
    args.extend(paths.iter().map(|path| {
        if path == "." {
            "HEAD^{tree}".to_owned()
        } else {
            format!("HEAD:{path}")
        }
    }));
    let revisions: Vec<_> = run_git(clone, &args.iter().map(String::as_str).collect::<Vec<_>>())?
        .lines()
        .map(str::to_owned)
        .collect();
    let reference = if dependency.reference.is_empty() {
        "HEAD".to_owned()
    } else {
        dependency.reference.clone()
    };
    Ok(PreparedDependency {
        selected,
        router: routed,
        input: DependencyInput {
            config: dependency.clone(),
            trees: revisions[1..].to_vec(),
        },
        resolved: ResolvedDependency {
            id: dependency.id.clone(),
            url: dependency.url.clone(),
            reference,
            commit: revisions[0].clone(),
            destinations: installed,
            ..ResolvedDependency::default()
        },
    })
}

fn inspect_skill_source(
    dependency: &Dependency,
    source: &Path,
    source_label: &str,
    clone: &Path,
    resolved_clone: &Path,
) -> Result<bool> {
    ensure!(
        source.is_dir() && source.join("SKILL.md").is_file(),
        "{} source is not a skill: {}",
        dependency.id,
        source_label
    );
    let resolved_source = fs::canonicalize(source)?;
    ensure!(
        resolved_source.starts_with(resolved_clone),
        "source symlink escapes repository: {}",
        source.display()
    );
    let mut has_symlinks = false;
    for ancestor in source
        .ancestors()
        .take_while(|ancestor| ancestor.starts_with(clone))
    {
        has_symlinks |= fs::symlink_metadata(ancestor)?.file_type().is_symlink();
    }

    for entry in WalkDir::new(source) {
        let entry = entry?;
        if entry.file_type().is_symlink() {
            has_symlinks = true;
            let resolved = fs::canonicalize(entry.path())?;
            ensure!(
                resolved.starts_with(resolved_clone),
                "source symlink escapes repository: {}",
                entry.path().display()
            );
        }
    }

    Ok(has_symlinks)
}

fn dependency_mappings(dependency: &Dependency, clone: &Path) -> Result<Vec<Mapping>> {
    if dependency.selection.mode != "discovery" {
        return Ok(dependency.selection.include.clone());
    }

    let mut mappings = Vec::new();
    let mut destinations = BTreeSet::new();
    for root in &dependency.selection.roots {
        let discovery_root = clone.join(&root.path);
        let entries = directory_names(&discovery_root).with_context(|| {
            format!(
                "{} discovery root does not exist: {}",
                dependency.id, root.path
            )
        })?;
        ensure!(
            discovery_root.is_dir(),
            "{} discovery root does not exist: {}",
            dependency.id,
            root.path
        );
        for name in entries {
            let source = discovery_root.join(&name);
            if root.exclude.contains(&name)
                || !source.is_dir()
                || !source.join("SKILL.md").is_file()
            {
                continue;
            }

            let destination = format!("{}{name}", root.prefix);
            ensure!(
                destinations.insert(destination.clone()),
                "{} discovers duplicate destination {destination} in {}",
                dependency.id,
                root.path
            );
            mappings.push(Mapping {
                source: source.strip_prefix(clone)?.to_string_lossy().into_owned(),
                destination,
            });
        }
    }

    Ok(mappings)
}

fn stage_generated_skills(
    stage: &Path,
    selected: Vec<SelectedSkill>,
    routers: Vec<RoutedCollection>,
) -> Result<()> {
    for skill in selected {
        let target = stage.join(&skill.relative);
        fs::create_dir_all(target.parent().context("skill has no parent")?)?;
        copy_skill_tree(&skill.source, &target, Some(&skill.repository))?;
        set_skill_name(
            &target,
            skill
                .relative
                .file_name()
                .context("skill has no name")?
                .to_str()
                .context("skill name is not UTF-8")?,
        )?;
        if skill.routed {
            route_guides(&target)?;
        }
    }

    for routed in routers {
        let members: Vec<_> = routed
            .members
            .into_iter()
            .map(|member| member.name)
            .collect();
        write_router(&stage.join(&routed.router.name), &routed.router, &members)?;
    }

    Ok(())
}

fn report_changes(
    out: &mut dyn Write,
    current: &Path,
    stage: &Path,
    old_names: &[String],
    new_names: &[String],
) -> Result<()> {
    for name in new_names {
        if !old_names.contains(name) {
            writeln!(out, "ADD {name}")?;
        } else if !trees_equal(&current.join(name), &stage.join(name))? {
            writeln!(out, "UPDATE {name}")?;
        }
    }

    for name in old_names {
        if !new_names.contains(name) {
            writeln!(out, "REMOVE {name}")?;
        }
    }

    Ok(())
}

fn publish_generation(
    lock: &mut fs::File,
    temporary: tempfile::TempDir,
    stage: &Path,
    current: &Path,
    live_fingerprint: &str,
    record: &mut SyncRecord,
) -> Result<()> {
    record.state.output = tree_fingerprint(stage)?;
    let lock_content = render_sync_lock(record)?;
    if live_fingerprint != record.state.output {
        let backup = temporary.path().join("previous-managed");
        let moved_old = match fs::symlink_metadata(current) {
            Ok(_) => {
                fs::rename(current, &backup)?;
                true
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if let Err(error) = fs::rename(stage, current) {
            if moved_old && let Err(restore) = fs::rename(&backup, current) {
                let recovery = temporary.keep();
                bail!(
                    "install failed: {error}; restore failed: {restore}; backup retained in {}",
                    recovery.display()
                );
            }

            return Err(error.into());
        }
    }

    write_sync_lock(lock, &lock_content)
}

/// Resolve dependencies and publish the manifest's generated skills atomically.
///
/// # Errors
///
/// Returns an error when dependency acquisition, source validation, generation,
/// or publication fails.
pub fn sync(
    root: &Path,
    manifest: &Manifest,
    dry_run: bool,
    describer: Option<&Describer>,
    out: &mut dyn Write,
) -> Result<()> {
    // Publishing would copy descriptions of this machine's private dependencies into Git.
    let publish = describer.is_some_and(|describer| describer.publish);
    ensure!(
        !publish || !root.join("deps.local.yaml").try_exists()?,
        "--publish-descriptions cannot run in a checkout with deps.local.yaml"
    );
    let mut lock = sync_lock(root)?;
    let cache = cache_root()?;
    fs::create_dir_all(&cache)?;
    let _cache_lock = sync_lock(&cache)?;
    let previous = read_sync_lock(&mut lock)?;
    let clones = acquire_dependencies(&manifest.dependencies, &cache)?;
    let temporary = Builder::new()
        .prefix(".skills-sync-")
        .tempdir_in(root.parent().context("skills root has no parent")?)?;
    let stage = temporary.path().join("_managed");
    fs::create_dir(&stage)?;
    let mut prepared = prepare_sync(manifest, &clones)?;

    // Routers skillctl added have no written description. Use the one a model wrote for
    // this exact skill set, ask the describe command for a new one, or fall back to names.
    let written_file = if publish {
        PUBLISHED_DESCRIPTIONS
    } else {
        LOCAL_DESCRIPTIONS
    };
    let published = read_generated_descriptions(root, PUBLISHED_DESCRIPTIONS)?;
    let mut generated = read_generated_descriptions(root, written_file)?;
    let mut generated_changed = false;
    for routed in &mut prepared.routers {
        if !routed.router.description.is_empty() {
            continue;
        }

        let name = routed.router.name.clone();
        let mut members = Vec::new();
        for member in &routed.members {
            members.push(MemberSummary {
                name: member.name.clone(),
                summary: skill_summary(&fs::read(member.source.join("SKILL.md"))?)?,
            });
        }

        let skills = members_fingerprint(&members);
        // Prefer a description written for this exact skill set, from either file.
        let cached = [generated.get(&name), published.get(&name)]
            .into_iter()
            .flatten()
            .min_by_key(|cached| cached.skills != skills);
        // A description for an older skill set still beats bare names.
        let mut description = cached.map(|cached| cached.description.clone());
        if cached.is_none_or(|cached| cached.skills != skills) {
            match describer.filter(|_| !dry_run) {
                Some(describer) => {
                    match run_describe_command(&describer.command, &name, &members) {
                        Ok(text) => {
                            writeln!(out, "DESCRIBE {name}")?;
                            generated.insert(
                                name.clone(),
                                GeneratedDescription {
                                    skills,
                                    description: text.clone(),
                                },
                            );
                            generated_changed = true;
                            description = Some(text);
                        }
                        Err(error) => writeln!(out, "WARN {name}: {error:#}")?,
                    }
                }
                None => writeln!(
                    out,
                    "NOTE {name}: router description is missing or out of date; \
                     pass --describe-command to write one"
                )?,
            }
        }

        routed.router.description =
            description.unwrap_or_else(|| name_based_description(&name, &members));
        prepared
            .inputs
            .router_descriptions
            .insert(name, routed.router.description.clone());
    }

    if generated_changed {
        write_generated_descriptions(root, written_file, &generated)?;
    }

    let current = root.join("_managed");
    let live_fingerprint = tree_fingerprint(&current)?;
    let state = GenerationState {
        inputs: prepared.inputs,
        output: live_fingerprint.clone(),
    };
    let mut record = SyncRecord {
        version: 1,
        dependencies: prepared.resolved,
        state,
    };
    if !live_fingerprint.is_empty() && previous.state == record.state {
        if !dry_run && previous != record {
            write_sync_lock(&mut lock, &render_sync_lock(&record)?)?;
        }

        writeln!(
            out,
            "{} {} managed skills (unchanged)",
            if dry_run {
                "Would install"
            } else {
                "Installed"
            },
            prepared.destinations.len()
        )?;
        return Ok(());
    }

    stage_generated_skills(&stage, prepared.selected, prepared.routers)?;
    let old_names = directory_names(&current)?;
    let new_names = directory_names(&stage)?;
    report_changes(out, &current, &stage, &old_names, &new_names)?;

    if dry_run {
        writeln!(out, "Would install {} managed skills", new_names.len())?;
        return Ok(());
    }

    publish_generation(
        &mut lock,
        temporary,
        &stage,
        &current,
        &live_fingerprint,
        &mut record,
    )?;
    writeln!(out, "Installed {} managed skills", new_names.len())?;
    Ok(())
}
