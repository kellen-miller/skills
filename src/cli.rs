use crate::{
    claude::install_claude,
    manifest::load_manifest,
    plugin::package_plugin,
    sync::{Describer, sync},
};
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
        no_claude: bool,
        /// Shell command that writes descriptions for routers skillctl added: it reads a
        /// prompt on standard input and prints one sentence. Overrides
        /// `defaults.describe_command` in deps.local.yaml.
        #[arg(long)]
        describe_command: Option<String>,
        /// Store new descriptions in the committed router-descriptions.yaml.
        #[arg(long, requires = "describe_command")]
        publish_descriptions: bool,
        #[arg(long)]
        root: Option<PathBuf>,
        #[arg(long)]
        claude_target: Option<PathBuf>,
    },
    InstallClaude {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        root: Option<PathBuf>,
        #[arg(long)]
        claude_target: Option<PathBuf>,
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

    let (root, target, dry_run, run_sync, no_claude, describe_flags) = match cli.command {
        Commands::PackagePlugin { .. } => unreachable!("handled above"),
        Commands::Sync {
            dry_run,
            no_claude,
            describe_command,
            publish_descriptions,
            root,
            claude_target,
        } => (
            root,
            claude_target,
            dry_run,
            true,
            no_claude,
            Some((describe_command, publish_descriptions)),
        ),
        Commands::InstallClaude {
            dry_run,
            root,
            claude_target,
        } => (root, claude_target, dry_run, false, false, None),
    };
    let root = discover_root(root.as_deref(), &home)?;
    let manifest = load_manifest(&root)?;
    if run_sync {
        let describer = describe_flags.and_then(|(command, publish)| {
            let command = command.or_else(|| manifest.describe_command.clone())?;
            Some(Describer { command, publish })
        });
        sync(&root, &manifest, dry_run, describer.as_ref(), out)?;
    }

    if !no_claude {
        install_claude(
            &root,
            &manifest,
            &target.unwrap_or_else(|| home.join(".claude/skills")),
            dry_run,
            out,
        )?;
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
