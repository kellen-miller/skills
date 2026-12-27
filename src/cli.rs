use crate::{install::install_skills, manifest::load_manifest, plugin::package_plugin, sync::sync};
use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use std::{
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(
    name = "skillctl",
    about = "Synchronize manifest-managed agent skills",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    PackagePlugin {
        #[arg(long)]
        root: Option<PathBuf>,
    },
    Sync {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        copy_to: Option<String>,
        /// Shell command that writes router descriptions: it reads a prompt on standard
        /// input and prints one sentence. Overrides `defaults.describe_command` in
        /// deps.local.yaml.
        #[arg(long)]
        describe_command: Option<String>,
        #[arg(long)]
        root: Option<PathBuf>,
    },
    Install {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        root: Option<PathBuf>,
        #[arg(long)]
        copy_to: Option<String>,
    },
}

/// Run one `skillctl` command using the supplied process arguments.
///
/// # Errors
///
/// Returns an error when argument parsing, root discovery, manifest validation, or
/// synchronization or installation fails.
pub fn run(args: Vec<OsString>, out: &mut dyn Write) -> Result<()> {
    let cli = Cli::try_parse_from(args)?;
    let home = std::env::home_dir().context("cannot determine home directory")?;
    if let Commands::PackagePlugin { root } = cli.command {
        let root = discover_root(root.as_deref(), &home)?;
        return package_plugin(&root, &load_manifest(&root)?, out);
    }

    let (root, dry_run, copy_to, describe) = match cli.command {
        Commands::PackagePlugin { .. } => unreachable!("handled above"),
        Commands::Sync {
            root,
            dry_run,
            copy_to,
            describe_command,
        } => (root, dry_run, copy_to, Some(describe_command)),
        Commands::Install {
            root,
            dry_run,
            copy_to,
        } => (root, dry_run, copy_to, None),
    };

    let root = discover_root(root.as_deref(), &home)?;
    let manifest = load_manifest(&root)?;
    let targets = if let Some(list) = copy_to {
        let names: Vec<_> = list.split(',').filter(|_| !list.is_empty()).collect();
        crate::manifest::destinations(&serde_yaml_ng::to_value(names)?, "--copy-to")?
    } else {
        manifest.copy_to.clone()
    };

    if let Some(command) = describe {
        let command = command.as_ref().or(manifest.describe_command.as_ref());
        sync(&root, &manifest, dry_run, command.map(String::as_str), out)?;
    }

    for destination in targets {
        let target = home.join(crate::manifest::destination_path(&destination)?);
        install_skills(&root, &manifest, &destination, &target, dry_run, out)?;
    }

    Ok(())
}

fn discover_root(explicit: Option<&Path>, home: &Path) -> Result<PathBuf> {
    if let Some(root) = explicit {
        return Ok(std::fs::canonicalize(root)?);
    }

    let current = std::env::current_dir()?;
    for directory in current.ancestors() {
        if directory.join("deps.yaml").is_file() {
            return Ok(std::fs::canonicalize(directory)?);
        }
    }

    let fallback = home.join(".agents/skills");
    if fallback.join("deps.yaml").is_file() {
        return Ok(std::fs::canonicalize(fallback)?);
    }

    bail!(
        "cannot find a skills checkout: run inside one, pass --root, or link it at ~/.agents/skills"
    )
}
