use crate::model::{Playlist, QualityTier, Track};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct LokalPaths {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub artwork_dir: PathBuf,
    pub thumb_cache_dir: PathBuf,
    pub imported_existing_db: bool,
}

impl LokalPaths {
    /// Auto-discover an existing Lokal Desktop database if present so users can test
    /// Lokal Rust Alpha immediately with their real library, likes, and playlists!
    pub fn resolve() -> Self {
        if let Ok(env_dir) = std::env::var("LOKAL_DATA_DIR") {
            let data_dir = PathBuf::from(env_dir);
            return Self::from_data_dir(data_dir);
        }

        // Standard Electron `app.getPath('userData') + '/data'` locations for productName "Lokal"
        let mut candidates = Vec::new();
        if let Some(cfg) = dirs::config_dir() {
            candidates.push(cfg.join("Lokal").join("data"));
            candidates.push(cfg.join("lokal").join("data"));
        }
        if let Some(data_local) = dirs::data_dir() {
            candidates.push(data_local.join("Lokal").join("data"));
        }

        for dir in &candidates {
            if dir.join("lokal.db").exists() {
                return Self::from_data_dir(dir.clone());
            }
        }

        let fallback = candidates
            .into_iter()
            .next()
            .unwrap_or_else(|| PathBuf::from("data"));
        Self::from_data_dir(fallback)
    }

    pub fn from_data_dir(data_dir: PathBuf) -> Self {
        let db_path = data_dir.join("lokal.db");
        let imported_existing_db = db_path.exists();
        let artwork_dir = data_dir.join("artwork");
        let thumb_cache_dir = data_dir.join("rust-thumbs");
        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::create_dir_all(&artwork_dir);
        let _ = std::fs::create_dir_all(&thumb_cache_dir);
        Self {
            data_dir,
            db_path,
            artwork_dir,
            thumb_cache_dir,
            imported_existing_db,
        }
    }
}

pub struct LokalDb {
    conn: Connection,
    pub paths: LokalPaths,
}

impl LokalDb {
    pub fn open(paths: LokalPaths) -> Result<Self> {
        let conn = Connection::open(&paths.db_path)
            .with_context(|| format!("failed to open sqlite db at {}", paths.db_path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        let db = Self { conn, paths };
        db.ensure_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let tmp = std::env::temp_dir().join(format!("lokal-test-{}", Uuid::new_v4()));
        let paths = LokalPaths::from_data_dir(tmp);
        let db = Self { conn, paths };
        db.ensure_schema()?;
        Ok(db)
    }

    fn ensure_schema(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS tracks (
                id TEXT PRIMARY KEY,
                file_path TEXT UNIQUE NOT NULL,
                file_hash TEXT NOT NULL,
                title TEXT NOT NULL,
                artist TEXT NOT NULL,
                album TEXT,
                album_artist TEXT,
                track_num INTEGER,
                disc_num INTEGER,
                year INTEGER,
                genre TEXT,
                duration REAL,
                artwork_path TEXT,
                bitrate INTEGER,
                last_modified INTEGER,
                play_count INTEGER DEFAULT 0,
                liked INTEGER DEFAULT 0,
                added_at INTEGER DEFAULT (unixepoch()),
                codec TEXT,
                lossless INTEGER,
                sample_rate INTEGER,
                bit_depth INTEGER,
                atmos_verified INTEGER,
                spectral_verdict TEXT
            );
            CREATE TABLE IF NOT EXISTS playlists (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                user_id TEXT DEFAULT 'guest',
                description TEXT,
                cover_path TEXT,
                created_at INTEGER DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS playlist_tracks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                playlist_id TEXT,
                track_id TEXT,
                position INTEGER,
                added_by TEXT DEFAULT 'guest',
                added_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS lyrics_cache (
                track_id TEXT PRIMARY KEY,
                lyrics_type TEXT,
                content TEXT,
                source TEXT,
                cached_at INTEGER DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT
            );
            CREATE TABLE IF NOT EXISTS play_history (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                user_id TEXT NOT NULL DEFAULT 'guest',
                track_id TEXT NOT NULL,
                seconds_played INTEGER DEFAULT 0,
                played_at INTEGER DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS track_waveforms (
                track_id TEXT PRIMARY KEY,
                peaks_json TEXT NOT NULL,
                updated_at INTEGER DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS discovery_cache (
                cache_key TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                updated_at INTEGER DEFAULT (unixepoch())
            );
            CREATE TABLE IF NOT EXISTS motion_art_cache (
                track_key TEXT PRIMARY KEY,
                payload_json TEXT NOT NULL,
                updated_at INTEGER DEFAULT (unixepoch())
            );
            CREATE INDEX IF NOT EXISTS idx_tracks_artist ON tracks(artist);
            CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album);
            CREATE INDEX IF NOT EXISTS idx_ph_time ON play_history(played_at);
            "#,
        )?;

        // Safely add any optional columns missing in older Electron Lokal DBs
        let existing_cols = self.table_columns("tracks")?;
        for (col, ty) in [
            ("disc_num", "INTEGER"),
            ("codec", "TEXT"),
            ("lossless", "INTEGER"),
            ("sample_rate", "INTEGER"),
            ("bit_depth", "INTEGER"),
            ("atmos_verified", "INTEGER"),
            ("spectral_verdict", "TEXT"),
            ("spectral_cutoff", "INTEGER"),
            ("spectral_checked_at", "INTEGER"),
            ("replaygain", "TEXT"),
        ] {
            if !existing_cols.contains(col) {
                let _ = self
                    .conn
                    .execute(&format!("ALTER TABLE tracks ADD COLUMN {col} {ty}"), []);
            }
        }
        Ok(())
    }

    fn table_columns(&self, table: &str) -> Result<HashSet<String>> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let cols = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(cols)
    }

    pub fn load_tracks(&self) -> Result<Vec<Track>> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT
                id,
                file_path,
                COALESCE(title, 'Unknown Track'),
                COALESCE(artist, 'Unknown Artist'),
                COALESCE(album, 'Unknown Album'),
                album_artist,
                track_num,
                disc_num,
                year,
                genre,
                COALESCE(duration, 0.0),
                artwork_path,
                bitrate,
                sample_rate,
                bit_depth,
                codec,
                COALESCE(lossless, 0),
                COALESCE(atmos_verified, 0),
                spectral_verdict,
                COALESCE(play_count, 0),
                COALESCE(liked, 0),
                COALESCE(added_at, 0)
            FROM tracks
            ORDER BY added_at DESC, album ASC, COALESCE(disc_num, 1) ASC, COALESCE(track_num, 9999) ASC, title ASC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            let file_path: String = row.get(1)?;
            let codec: Option<String> = row.get(15)?;
            let lossless = row.get::<_, i64>(16).unwrap_or(0) != 0;
            let sample_rate = row
                .get::<_, Option<i64>>(13)?
                .and_then(|v| u32::try_from(v).ok());
            let bit_depth = row
                .get::<_, Option<i64>>(14)?
                .and_then(|v| u32::try_from(v).ok());
            let bitrate_kbps = row
                .get::<_, Option<i64>>(12)?
                .and_then(|v| u32::try_from(v).ok());
            let atmos_verified = row.get::<_, i64>(17).unwrap_or(0) != 0;
            let spectral_verdict: Option<String> = row.get(18)?;
            let quality_tier = Track::classify_quality(
                codec.as_deref(),
                lossless,
                sample_rate,
                bit_depth,
                bitrate_kbps,
                atmos_verified,
                spectral_verdict.as_deref(),
            );
            let raw_art: Option<String> = row.get(11)?;
            let artwork_path = raw_art.map(|p| self.resolve_artwork_path(&p));

            Ok(Track {
                id: row.get(0)?,
                file_path,
                title: row.get(2)?,
                artist: row.get(3)?,
                album: row.get(4)?,
                album_artist: row.get(5)?,
                track_num: row
                    .get::<_, Option<i64>>(6)?
                    .and_then(|v| u32::try_from(v).ok()),
                disc_num: row
                    .get::<_, Option<i64>>(7)?
                    .and_then(|v| u32::try_from(v).ok()),
                year: row.get(8)?,
                genre: row.get(9)?,
                duration_secs: row.get(10)?,
                artwork_path,
                bitrate_kbps,
                sample_rate,
                bit_depth,
                codec,
                lossless,
                atmos_verified,
                spectral_verdict,
                play_count: row.get::<_, i64>(19).unwrap_or(0).max(0) as u32,
                liked: row.get::<_, i64>(20).unwrap_or(0) != 0,
                added_at: row.get(21)?,
                quality_tier,
            })
        })?;

        let mut tracks = Vec::new();
        for r in rows {
            if let Ok(t) = r {
                tracks.push(t);
            }
        }
        Ok(tracks)
    }

    fn resolve_artwork_path(&self, raw: &str) -> String {
        let p = Path::new(raw);
        if p.is_absolute() && p.exists() {
            return raw.to_string();
        }
        let in_art = self.paths.artwork_dir.join(raw);
        if in_art.exists() {
            return in_art.to_string_lossy().into_owned();
        }
        let in_data = self.paths.data_dir.join(raw);
        if in_data.exists() {
            return in_data.to_string_lossy().into_owned();
        }
        raw.to_string()
    }

    pub fn existing_mtimes(&self) -> Result<HashMap<String, i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT file_path, COALESCE(last_modified, 0) FROM tracks")?;
        let mut map = HashMap::new();
        let rows = stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))?;
        for r in rows.flatten() {
            map.insert(r.0, r.1);
        }
        Ok(map)
    }

    pub fn upsert_scanned_tracks(&mut self, tracks: &[(Track, i64)]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let mut count = 0usize;
        {
            let mut stmt = tx.prepare(
                r#"
                INSERT INTO tracks (
                    id, file_path, file_hash, title, artist, album, album_artist,
                    track_num, disc_num, year, genre, duration, artwork_path,
                    bitrate, last_modified, codec, lossless, sample_rate, bit_depth,
                    atmos_verified, spectral_verdict, added_at
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                    ?8, ?9, ?10, ?11, ?12, ?13,
                    ?14, ?15, ?16, ?17, ?18, ?19,
                    ?20, ?21, ?22
                )
                ON CONFLICT(file_path) DO UPDATE SET
                    title = excluded.title,
                    artist = excluded.artist,
                    album = excluded.album,
                    album_artist = excluded.album_artist,
                    track_num = excluded.track_num,
                    disc_num = excluded.disc_num,
                    year = excluded.year,
                    genre = excluded.genre,
                    duration = excluded.duration,
                    artwork_path = COALESCE(excluded.artwork_path, tracks.artwork_path),
                    bitrate = excluded.bitrate,
                    last_modified = excluded.last_modified,
                    codec = excluded.codec,
                    lossless = excluded.lossless,
                    sample_rate = excluded.sample_rate,
                    bit_depth = excluded.bit_depth
                "#,
            )?;

            for (t, mtime) in tracks {
                let hash = format!("rs:{}:{mtime}", t.id);
                stmt.execute(params![
                    t.id,
                    t.file_path,
                    hash,
                    t.title,
                    t.artist,
                    t.album,
                    t.album_artist,
                    t.track_num.map(|v| v as i64),
                    t.disc_num.map(|v| v as i64),
                    t.year,
                    t.genre,
                    t.duration_secs,
                    t.artwork_path,
                    t.bitrate_kbps.map(|v| v as i64),
                    mtime,
                    t.codec,
                    if t.lossless { 1i64 } else { 0i64 },
                    t.sample_rate.map(|v| v as i64),
                    t.bit_depth.map(|v| v as i64),
                    if t.atmos_verified { 1i64 } else { 0i64 },
                    t.spectral_verdict,
                    t.added_at,
                ])?;
                count += 1;
            }
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn set_liked(&self, track_id: &str, liked: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET liked = ?1 WHERE id = ?2",
            params![if liked { 1i64 } else { 0i64 }, track_id],
        )?;
        Ok(())
    }

    pub fn increment_play_count(&self, track_id: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET play_count = COALESCE(play_count, 0) + 1 WHERE id = ?1",
            params![track_id],
        )?;
        Ok(())
    }

    pub fn load_playlists(&self) -> Result<Vec<Playlist>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, description, cover_path FROM playlists ORDER BY created_at DESC, name ASC",
        )?;
        let mut playlists: Vec<Playlist> = stmt
            .query_map([], |row| {
                Ok(Playlist {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    cover_path: row.get(3)?,
                    track_ids: Vec::new(),
                })
            })?
            .filter_map(|r| r.ok())
            .collect();

        let mut pt_stmt = self.conn.prepare(
            "SELECT playlist_id, track_id FROM playlist_tracks ORDER BY COALESCE(position, id) ASC",
        )?;
        let mut by_pl: HashMap<String, Vec<String>> = HashMap::new();
        let rows = pt_stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        for r in rows.flatten() {
            by_pl.entry(r.0).or_default().push(r.1);
        }

        for pl in &mut playlists {
            if let Some(ids) = by_pl.remove(&pl.id) {
                pl.track_ids = ids;
            }
            if let Some(ref c) = pl.cover_path {
                pl.cover_path = Some(self.resolve_artwork_path(c));
            }
        }
        Ok(playlists)
    }

    pub fn create_playlist(&self, name: &str) -> Result<Playlist> {
        let id = Uuid::new_v4().to_string();
        self.conn.execute(
            "INSERT INTO playlists (id, name, user_id) VALUES (?1, ?2, 'guest')",
            params![id, name],
        )?;
        Ok(Playlist {
            id,
            name: name.to_string(),
            description: None,
            cover_path: None,
            track_ids: Vec::new(),
        })
    }

    pub fn add_track_to_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()> {
        let next_pos: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_tracks WHERE playlist_id = ?1",
                params![playlist_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        self.conn.execute(
            "INSERT INTO playlist_tracks (playlist_id, track_id, position, added_at) VALUES (?1, ?2, ?3, unixepoch())",
            params![playlist_id, track_id, next_pos],
        )?;
        Ok(())
    }

    pub fn get_cached_lyrics(&self, track_id: &str) -> Result<Option<(String, String)>> {
        self.conn
            .query_row(
                "SELECT content, COALESCE(source, 'Cache') FROM lyrics_cache WHERE track_id = ?1",
                params![track_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn save_cached_lyrics(
        &self,
        track_id: &str,
        lyrics_type: &str,
        content: &str,
        source: &str,
    ) -> Result<()> {
        self.conn.execute(
            r#"
            INSERT INTO lyrics_cache (track_id, lyrics_type, content, source, cached_at)
            VALUES (?1, ?2, ?3, ?4, unixepoch())
            ON CONFLICT(track_id) DO UPDATE SET
                lyrics_type = excluded.lyrics_type,
                content = excluded.content,
                source = excluded.source,
                cached_at = unixepoch()
            "#,
            params![track_id, lyrics_type, content, source],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        self.conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_music_folders(&self) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        if let Some(raw) = self.get_setting("rust_music_folders") {
            if let Ok(parsed) = serde_json::from_str::<Vec<String>>(&raw) {
                for p in parsed {
                    let pb = PathBuf::from(p);
                    if pb.exists() && !folders.contains(&pb) {
                        folders.push(pb);
                    }
                }
            }
        }
        // Also respect legacy Electron `music_folder` setting
        if let Some(legacy) = self.get_setting("music_folder") {
            let pb = PathBuf::from(legacy.trim());
            if !legacy.trim().is_empty() && pb.exists() && !folders.contains(&pb) {
                folders.push(pb);
            }
        }
        folders
    }

    pub fn save_music_folders(&self, folders: &[PathBuf]) -> Result<()> {
        let strings: Vec<String> = folders
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let json = serde_json::to_string(&strings)?;
        self.set_setting("rust_music_folders", &json)?;
        if let Some(first) = strings.first() {
            let _ = self.set_setting("music_folder", first);
        }
        Ok(())
    }

    pub fn record_play_history(&self, track_id: &str, seconds_played: u64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO play_history (user_id, track_id, seconds_played, played_at) VALUES ('guest', ?1, ?2, unixepoch())",
            params![track_id, seconds_played as i64],
        )?;
        Ok(())
    }

    pub fn load_play_history(&self) -> Result<Vec<crate::recap::PlayHistoryRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT track_id, COALESCE(seconds_played, 0), COALESCE(played_at, 0) FROM play_history ORDER BY played_at DESC LIMIT 50000",
        )?;
        let rows = stmt
            .query_map([], |row| {
                Ok(crate::recap::PlayHistoryRow {
                    track_id: row.get(0)?,
                    seconds_played: row.get::<_, i64>(1).unwrap_or(0).max(0) as u64,
                    played_at: row.get(2)?,
                })
            })?
            .filter_map(|r| r.ok())
            .collect();
        Ok(rows)
    }

    /// Return up to `limit` distinct most recently played track IDs (newest first) for Smart Shuffle.
    pub fn recent_played_track_ids(&self, limit: usize) -> Vec<String> {
        let fetch_limit = (limit.saturating_mul(4)).max(limit).min(2000) as i64;
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT track_id FROM play_history ORDER BY played_at DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let mut seen = std::collections::HashSet::with_capacity(limit);
        let mut out = Vec::with_capacity(limit);
        if let Ok(iter) = stmt.query_map(params![fetch_limit], |row| row.get::<_, String>(0)) {
            for id in iter.flatten() {
                if seen.insert(id.clone()) {
                    out.push(id);
                    if out.len() >= limit {
                        break;
                    }
                }
            }
        }
        out
    }

    pub fn save_spectral_result(
        &self,
        track_id: &str,
        verdict: &str,
        cutoff_hz: Option<u32>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET spectral_verdict = ?1, spectral_cutoff = ?2, spectral_checked_at = unixepoch() WHERE id = ?3",
            params![verdict, cutoff_hz.map(|c| c as i64), track_id],
        )?;
        Ok(())
    }

    pub fn update_track_metadata(&self, track_id: &str, edit: &crate::tagger::TagEdit) -> Result<()> {
        self.conn.execute(
            "UPDATE tracks SET title = ?1, artist = ?2, album = ?3, genre = ?4, year = ?5, track_num = ?6 WHERE id = ?7",
            params![
                edit.title,
                edit.artist,
                edit.album,
                edit.genre,
                edit.year,
                edit.track_num.map(|n| n as i64),
                track_id
            ],
        )?;
        Ok(())
    }

    pub fn delete_playlist(&self, playlist_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM playlist_tracks WHERE playlist_id = ?1",
            params![playlist_id],
        )?;
        self.conn.execute("DELETE FROM playlists WHERE id = ?1", params![playlist_id])?;
        Ok(())
    }

    pub fn remove_track_from_playlist(&self, playlist_id: &str, track_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2",
            params![playlist_id, track_id],
        )?;
        Ok(())
    }

    pub fn clear_lyrics_cache(&self) -> Result<usize> {
        let deleted = self.conn.execute("DELETE FROM lyrics_cache", [])?;
        Ok(deleted)
    }

    pub fn get_cached_lyrics_count(&self) -> usize {
        self.conn
            .query_row("SELECT COUNT(*) FROM lyrics_cache", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
            .max(0) as usize
    }

    pub fn delete_track(&self, track_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM playlist_tracks WHERE track_id = ?1",
            params![track_id],
        )?;
        self.conn.execute(
            "DELETE FROM lyrics_cache WHERE track_id = ?1",
            params![track_id],
        )?;
        self.conn.execute("DELETE FROM tracks WHERE id = ?1", params![track_id])?;
        Ok(())
    }

    pub fn export_play_history_json(&self) -> Result<String> {
        let history = self.load_play_history()?;
        let rows: Vec<serde_json::Value> = history
            .into_iter()
            .map(|h| {
                serde_json::json!({
                    "track_id": h.track_id,
                    "seconds_played": h.seconds_played,
                    "played_at": h.played_at,
                })
            })
            .collect();
        Ok(serde_json::to_string_pretty(&rows)?)
    }

    pub fn get_waveform_peaks(&self, track_id: &str) -> Option<Vec<f32>> {
        let raw: String = self
            .conn
            .query_row(
                "SELECT peaks_json FROM track_waveforms WHERE track_id = ?1",
                params![track_id],
                |r| r.get(0),
            )
            .optional()
            .ok()??;
        serde_json::from_str::<Vec<f32>>(&raw).ok()
    }

    pub fn save_waveform_peaks(&self, track_id: &str, peaks: &[f32]) -> Result<()> {
        let json = serde_json::to_string(peaks)?;
        self.conn.execute(
            "INSERT INTO track_waveforms (track_id, peaks_json, updated_at) VALUES (?1, ?2, unixepoch())
             ON CONFLICT(track_id) DO UPDATE SET peaks_json = excluded.peaks_json, updated_at = unixepoch()",
            params![track_id, json],
        )?;
        Ok(())
    }

    pub fn get_cached_json(&self, table: &str, key: &str) -> Option<(String, i64)> {
        let sql = match table {
            "discovery" => "SELECT payload_json, updated_at FROM discovery_cache WHERE cache_key = ?1",
            "motion" => "SELECT payload_json, updated_at FROM motion_art_cache WHERE track_key = ?1",
            _ => return None,
        };
        self.conn
            .query_row(sql, params![key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()?
    }

    pub fn save_cached_json(&self, table: &str, key: &str, json: &str) -> Result<()> {
        let sql = match table {
            "discovery" => "INSERT INTO discovery_cache (cache_key, payload_json, updated_at) VALUES (?1, ?2, unixepoch()) ON CONFLICT(cache_key) DO UPDATE SET payload_json = excluded.payload_json, updated_at = unixepoch()",
            "motion" => "INSERT INTO motion_art_cache (track_key, payload_json, updated_at) VALUES (?1, ?2, unixepoch()) ON CONFLICT(track_key) DO UPDATE SET payload_json = excluded.payload_json, updated_at = unixepoch()",
            _ => return Ok(()),
        };
        self.conn.execute(sql, params![key, json])?;
        Ok(())
    }
}

#[allow(dead_code)]
fn _assert_tier(_: QualityTier) {}
