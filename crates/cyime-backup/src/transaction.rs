//! Stage every restore target before committing any file. Each temporary file
//! lives on the same filesystem as its target, including when XDG roots differ.
use crate::{full, util, BackupError, ConflictMode};
use cyime_protocol::{RestoreReport, XdgPaths};
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use tempfile::NamedTempFile;

pub(crate) enum Content {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub(crate) struct Change {
    pub label: String,
    pub target: PathBuf,
    pub content: Content,
}

pub(crate) fn settings(
    paths: &XdgPaths,
    text: String,
    mode: ConflictMode,
) -> Result<Content, BackupError> {
    util::validate_settings(text.as_bytes())?;
    let target = paths.config_file();
    let text = if mode == ConflictMode::Merge && !util::is_symlink(&target) {
        let existing = util::optional_file(&target)?.unwrap_or_default();
        let existing = std::str::from_utf8(&existing)
            .map_err(|e| BackupError::InvalidManifest(e.to_string()))?;
        let merged =
            util::merge_toml_texts(existing, &text).map_err(BackupError::InvalidManifest)?;
        util::validate_settings(merged.as_bytes())?;
        merged
    } else {
        text
    };
    Ok(Content::Bytes(text.into_bytes()))
}

struct Staged {
    target: PathBuf,
    next: NamedTempFile,
    previous: Option<NamedTempFile>,
}

fn preflight(change: &Change) -> io::Result<bool> {
    match fs::symlink_metadata(&change.target) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "restore target is not a regular file: {}",
                change.target.display()
            ),
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

pub(crate) fn apply(
    paths: &XdgPaths,
    version: &str,
    prefix: &str,
    ops: Vec<Change>,
    report: &mut RestoreReport,
) -> Result<(), BackupError> {
    let dict = paths.data_dir().join("user_dict.json");
    let _lock = if !report.dry_run && ops.iter().any(|op| op.target == dict) {
        Some(cyime_protocol::lock_user_dict(&dict)?)
    } else {
        None
    };
    let mut seen = BTreeSet::new();
    let mut planned = Vec::new();
    for op in ops {
        if !seen.insert(op.target.clone()) {
            return Err(BackupError::InvalidArchive(format!(
                "duplicate restore target: {}",
                op.label
            )));
        }
        if util::is_symlink(&op.target) {
            report
                .conflicts
                .push(format!("{}: symbolic link skipped", op.label));
            report.skipped_files.push(op.label);
            continue;
        }
        let exists = preflight(&op)?;
        report.restored_files.push(op.label.clone());
        planned.push((op, exists));
    }
    if report.dry_run || planned.is_empty() {
        return Ok(());
    }
    full::safety_copy(paths, version, prefix)?;
    let mut staged = Vec::new();
    for (op, exists) in planned {
        let dir = op
            .target
            .parent()
            .ok_or_else(|| BackupError::UnsafeEntry(op.target.display().to_string()))?;
        util::ensure_dir_700(dir)?;
        let mut next = NamedTempFile::new_in(dir)?;
        match op.content {
            Content::Bytes(bytes) => next.write_all(&bytes)?,
            Content::File(source) => {
                io::copy(&mut fs::File::open(source)?, &mut next)?;
            }
        }
        next.as_file().sync_all()?;
        let previous = if exists {
            let mut copy = NamedTempFile::new_in(dir)?;
            io::copy(&mut fs::File::open(&op.target)?, &mut copy)?;
            copy.as_file().sync_all()?;
            Some(copy)
        } else {
            None
        };
        staged.push(Staged {
            target: op.target,
            next,
            previous,
        });
    }
    let mut committed: Vec<(PathBuf, Option<NamedTempFile>)> = Vec::new();
    for op in staged {
        let result = if op.previous.is_some() {
            op.next.persist(&op.target)
        } else {
            op.next.persist_noclobber(&op.target)
        };
        if let Err(e) = result {
            let mut errors = vec![format!("commit {}: {}", op.target.display(), e.error)];
            for (target, old) in committed.into_iter().rev() {
                let rollback = match old {
                    Some(tmp) => tmp.persist(&target).map(|_| ()).map_err(|e| e.error),
                    None => fs::remove_file(&target),
                };
                if let Err(err) = rollback {
                    errors.push(format!("rollback {}: {err}", target.display()));
                }
            }
            return Err(io::Error::other(errors.join(", ")).into());
        }
        committed.push((op.target, op.previous));
    }
    Ok(())
}
