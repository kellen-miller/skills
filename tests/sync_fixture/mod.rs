//! A skills checkout wired to a local Git repository, for driving `skillctl` end to end.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::TempDir;

pub(crate) const SOURCE_URL: &str = "https://github.com/example/source.git";

pub(crate) struct Fixture {
    pub(crate) _temporary: TempDir,
    pub(crate) root: PathBuf,
    pub(crate) source: PathBuf,
    pub(crate) cache: PathBuf,
    pub(crate) target: PathBuf,
    pub(crate) dependency: Value,
}

impl Fixture {
    pub(crate) fn new() -> Result<Self> {
        let temporary = tempfile::tempdir()?;
        let root = temporary.path().join("skills");
        let source = temporary.path().join("source");
        let cache = temporary.path().join("cache");
        let target = temporary.path().join("claude");
        fs::create_dir_all(&root)?;
        write(
            source.join("skills/alpha/SKILL.md"),
            "---\nname: alpha\n---\n",
        )?;
        let fixture = Self {
            _temporary: temporary,
            root,
            source,
            cache,
            target,
            dependency: json!({
                "id": "example", "url": SOURCE_URL, "ref": "HEAD", "claude": true,
                "selection": {"mode": "explicit", "include": [
                    {"source": "skills/alpha", "destination": "alpha"}
                ]}
            }),
        };
        fixture.git(&["init", "-b", "main"])?;
        fixture.git(&["config", "user.name", "Test User"])?;
        fixture.git(&["config", "user.email", "test@example.com"])?;
        fixture.git(&["config", "commit.gpgsign", "false"])?;
        fixture.commit()?;
        fixture.manifest()?;
        Ok(fixture)
    }

    pub(crate) fn manifest(&self) -> Result<()> {
        write(
            self.root.join("deps.yaml"),
            serde_json::to_string(&json!({"version": 1, "dependencies": [&self.dependency]}))?,
        )
    }

    pub(crate) fn git(&self, args: &[&str]) -> Result<String> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.source)
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()?;
        success(&output);
        Ok(String::from_utf8(output.stdout)?.trim().to_owned())
    }

    pub(crate) fn commit(&self) -> Result<()> {
        self.git(&["add", "-A"])?;
        self.git(&["commit", "-qm", "Update fixture"])?;
        Ok(())
    }

    pub(crate) fn run(&self, command: &str, flags: &[&str]) -> Result<Output> {
        let mut process = Command::new(env!("CARGO_BIN_EXE_skillctl"));
        process
            .arg(command)
            .arg("--root")
            .arg(&self.root)
            .args(flags)
            .env("XDG_CACHE_HOME", &self.cache)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_COUNT", "1")
            .env(
                "GIT_CONFIG_KEY_0",
                format!("url.file://{}.insteadOf", self.source.display()),
            )
            .env("GIT_CONFIG_VALUE_0", SOURCE_URL)
            .env("GIT_TERMINAL_PROMPT", "0");
        if command == "sync" {
            process
                .arg("--no-claude")
                .arg("--omp-target")
                .arg(self.cache.join("omp"));
        } else {
            process.arg("--claude-target").arg(&self.target);
        }

        Ok(process.output()?)
    }

    pub(crate) fn sync(&self) -> Result<String> {
        let output = self.run("sync", &[])?;
        success(&output);
        Ok(String::from_utf8(output.stdout)?)
    }

    pub(crate) fn claude(&self, flags: &[&str]) -> Result<String> {
        let output = self.run("install-claude", flags)?;
        success(&output);
        Ok(String::from_utf8(output.stdout)?)
    }

    pub(crate) fn installed(&self) -> PathBuf {
        self.root.join("_managed/alpha/SKILL.md")
    }

    pub(crate) fn lock_path(&self) -> PathBuf {
        self.root.join(".skillctl.lock")
    }

    pub(crate) fn lock(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&fs::read(self.lock_path())?)?)
    }
}

pub(crate) fn write(path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> Result<()> {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().context("fixture file has no parent")?)?;
    fs::write(path, content)?;
    Ok(())
}

pub(crate) fn success(output: &Output) {
    assert!(
        output.status.success(),
        "status: {}\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(crate) fn absent(path: impl AsRef<Path>) -> Result<()> {
    match fs::symlink_metadata(path.as_ref()) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Ok(_) => bail!("{} unexpectedly exists", path.as_ref().display()),
        Err(error) => Err(error.into()),
    }
}
