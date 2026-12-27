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
        no_claude: bool,
        #[arg(long)]
        no_omp: bool,
        #[arg(long)]
        omp_target: Option<PathBuf>,
        /// Shell command that writes router descriptions: it reads a prompt on standard
        /// input and prints one sentence. Overrides `defaults.describe_command` in
        /// deps.local.yaml.
        #[arg(long)]
        describe_command: Option<String>,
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

    let omp = match &cli.command {
        Commands::Sync {
            no_omp: false,
            omp_target,
            ..
        } => Some(
            omp_target
                .clone()
                .unwrap_or_else(|| home.join(".omp/agent/skills")),
        ),
        _ => None,
    };

    let (root, target, dry_run, run_sync, no_claude, describe_command) = match cli.command {
        Commands::PackagePlugin { .. } => unreachable!("handled above"),
        Commands::Sync {
            dry_run,
            no_claude,
            describe_command,
            root,
            claude_target,
            ..
        } => (
            root,
            claude_target,
            dry_run,
            true,
            no_claude,
            describe_command,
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
        let describe_command = describe_command.or_else(|| manifest.describe_command.clone());
        sync(&root, &manifest, dry_run, describe_command.as_deref(), out)?;
    }

    if let Some(target) = omp {
        install_skills(&root, &manifest, false, &target, dry_run, out)?;
    }

    if !no_claude {
        install_skills(
            &root,
            &manifest,
            true,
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
