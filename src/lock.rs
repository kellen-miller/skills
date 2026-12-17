use crate::{generation::render_template, manifest::Dependency};
use anyhow::{Context, Result, bail};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResolvedDependency {
    pub id: String,
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty", default)]
    pub path: String,
    #[serde(rename = "ref")]
    pub reference: String,
    pub commit: String,
    /// Top-level folders this dependency installed under `_managed`.
    #[serde(default)]
    pub destinations: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DependencyInput {
    pub config: Dependency,
    pub trees: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GenerationInputs {
    pub generator: String,
    pub durable_roots: Vec<String>,
    pub dependencies: Vec<DependencyInput>,
    /// The description each router was installed with, by router name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty", default)]
    pub router_descriptions: BTreeMap<String, RouterDescription>,
}

/// A router's description, kept so a model is asked again only when its skills change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RouterDescription {
    /// Fingerprint of the skills a model described; empty when the text is only their names.
    pub skills: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct GenerationState {
    pub inputs: GenerationInputs,
    pub output: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SyncRecord {
    pub version: u32,
    pub dependencies: Vec<ResolvedDependency>,
    pub state: GenerationState,
}

pub(crate) fn sync_lock(root: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(".skillctl.lock"))?;
    if let Err(error) = FileExt::try_lock_exclusive(&file) {
        if error.kind() == std::io::ErrorKind::WouldBlock {
            bail!("another sync is in progress");
        }

        return Err(error).context("cannot lock synchronization");
    }

    Ok(file)
}

pub(crate) fn read_sync_lock(lock: &mut File) -> Result<SyncRecord> {
    let mut content = Vec::new();
    lock.seek(SeekFrom::Start(0))?;
    lock.read_to_end(&mut content)?;
    // Full-file parsing rejects torn shorter writes with trailing old metadata.
    Ok(serde_json::from_slice::<SyncRecord>(&content)
        .ok()
        .filter(|record| record.version == 1)
        .unwrap_or_default())
}

pub(crate) fn render_sync_lock(record: &SyncRecord) -> Result<Vec<u8>> {
    let content = render_template("lock.json.j2", serde_json::to_value(record)?)?;
    serde_json::from_slice::<SyncRecord>(&content)
        .context("lock template produced invalid JSON")?;
    Ok(content)
}

pub(crate) fn write_sync_lock(file: &mut File, content: &[u8]) -> Result<()> {
    // Keep the locked inode stable. A torn write is rejected on the next read.
    file.seek(SeekFrom::Start(0))?;
    file.write_all(content)?;
    file.set_len(content.len() as u64)?;
    file.sync_all()?;
    Ok(())
}
