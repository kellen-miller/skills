//! Descriptions for routers, written by a model the user chose.

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    process::{Command, Stdio},
};

const SUMMARY_LIMIT: usize = 200;
/// Characters the model is asked for. Its answer is cut at half as much again.
const DESCRIPTION_LIMIT: usize = 400;

/// One routed skill as the describing model sees it.
pub(crate) struct MemberSummary {
    pub name: String,
    pub summary: String,
}

/// Identify a router's skill set, so a description is rewritten only when the set changes.
pub(crate) fn members_fingerprint(members: &[MemberSummary]) -> String {
    let mut digest = Sha256::new();
    for member in members {
        for part in [&member.name, &member.summary] {
            digest.update(part.len().to_le_bytes());
            digest.update(part.as_bytes());
        }
    }

    hex::encode(digest.finalize())
}

/// Describe a router from its skill names alone, for when no model has described it.
pub(crate) fn name_based_description(router: &str, members: &[MemberSummary]) -> String {
    let mut description = format!("Use for {router}:");
    for (index, member) in members.iter().enumerate() {
        if description.len() + member.name.len() > DESCRIPTION_LIMIT {
            description.push_str(&format!(" and {} more", members.len() - index));
            break;
        }

        description.push_str(if index == 0 { " " } else { ", " });
        description.push_str(&member.name);
    }

    description.push('.');
    description
}

/// Run the user's describe command: the prompt goes to its standard input and the
/// description comes back on its standard output.
pub(crate) fn run_describe_command(
    command: &str,
    router: &str,
    members: &[MemberSummary],
) -> Result<String> {
    let mut prompt = format!(
        "Write one sentence of at most {DESCRIPTION_LIMIT} characters that tells a coding agent when to open \
         this collection of skills. Start with \"Use for\". Name the main topics the skills \
         cover. Output only the sentence.\n\nCollection: {router}\nSkills:\n"
    );
    for member in members {
        let summary: String = member.summary.chars().take(SUMMARY_LIMIT).collect();
        prompt.push_str(&format!("- {}: {summary}\n", member.name));
    }

    let (shell, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    let mut child = Command::new(shell)
        .arg(flag)
        .arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("cannot start the describe command")?;
    let mut input = child
        .stdin
        .take()
        .context("describe command has no standard input")?;
    match input.write_all(prompt.as_bytes()) {
        Ok(()) => {}
        // The command may answer without reading the whole prompt.
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {}
        Err(error) => return Err(error).context("cannot send the prompt to the describe command"),
    }
    drop(input);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        bail!(
            "describe command exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }

    // Model output is untrusted and lands in every session: keep one bounded line.
    let answer = String::from_utf8_lossy(&output.stdout);
    let line = answer
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|line| !line.is_empty())
        .context("describe command printed nothing")?;
    Ok(line
        .trim_matches(['"', '\'', '`'])
        .chars()
        // Leave room for a model that runs over, but not for a second paragraph.
        .take(DESCRIPTION_LIMIT + DESCRIPTION_LIMIT / 2)
        .collect())
}
