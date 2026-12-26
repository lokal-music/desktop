//! Portable backup & restore helper for `lokal.db` and app settings (`electron/automaticBackups.js`).

use crate::db::LokalPaths;
use anyhow::{Context, Result};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};

pub fn backup_dir(paths: &LokalPaths) -> PathBuf {
    let dir = paths.data_dir.join("backups");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Creates a timestamped copy of `lokal.db` inside `<data_dir>/backups/`.
pub fn create_database_backup(paths: &LokalPaths) -> Result<PathBuf> {
    if !paths.db_path.exists() {
        anyhow::bail!("Database file does not exist yet");
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let dest = backup_dir(paths).join(format!("lokal-backup-{stamp}.db"));
    fs::copy(&paths.db_path, &dest)
        .with_context(|| format!("failed to copy database to {}", dest.display()))?;
    prune_old_backups(paths, 10);
    Ok(dest)
}

pub fn list_backups(paths: &LokalPaths) -> Vec<(PathBuf, u64)> {
    let dir = backup_dir(paths);
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("db") {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            out.push((p, size));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

pub fn prune_old_backups(paths: &LokalPaths, keep: usize) {
    let list = list_backups(paths);
    for (old_path, _) in list.into_iter().skip(keep) {
        let _ = fs::remove_file(old_path);
    }
}

pub fn restore_database_backup(backup_file: &Path, paths: &LokalPaths) -> Result<()> {
    if !backup_file.exists() {
        anyhow::bail!("Backup file not found: {}", backup_file.display());
    }
    let _ = create_database_backup(paths);
    fs::copy(backup_file, &paths.db_path)?;
    Ok(())
}
