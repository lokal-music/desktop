use crate::model::{Playlist, QualityTier, Track};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct UserProfile {
    pub id: String,
    pub username: String,
    pub avatar_path: Option<String>,
}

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

        // Standard Electron `app.getPath('userData') + '/data'` locations (prioritize `lokal-music`!)
        let mut candidates = Vec::new();
        if let Some(cfg) = dirs::config_dir() {
            candidates.push(cfg.join("lokal-music").join("data"));
            candidates.push(cfg.join("Lokal Music").join("data"));
            candidates.push(cfg.join("Lokal").join("data"));
            candidates.push(cfg.join("lokal").join("data"));
        }
        if let Some(data_local) = dirs::data_dir() {
            candidates.push(data_local.join("lokal-music").join("data"));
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
        // Union Electron's `user_likes` table (when present) into `track.liked`
        let user_liked_ids: HashSet<String> = if self.table_exists("user_likes") {
            self.conn
                .prepare("SELECT track_id FROM user_likes")
                .and_then(|mut s| {
                    let rows = s.query_map([], |r| r.get::<_, String>(0))?;
                    Ok(rows.filter_map(|r| r.ok()).collect())
                })
                .unwrap_or_default()
        } else {
            HashSet::new()
        };

        let track_cols = self.table_columns("tracks").unwrap_or_default();
        let genres_expr = if track_cols.contains("genres") {
            "genres"
        } else {
            "NULL"
        };
        let query = format!(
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
                COALESCE(added_at, 0),
                {genres_expr}
            FROM tracks
            WHERE file_path NOT LIKE 'ghost://%' OR file_path LIKE 'ghost://mobile/%'
            ORDER BY added_at DESC, album ASC, COALESCE(disc_num, 1) ASC, COALESCE(track_num, 9999) ASC, title ASC
            "#
        );
        let mut stmt = self.conn.prepare(&query)?;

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
            let genre: Option<String> = row.get(9)?;
            let raw_genres: Option<String> = row.get(22)?;
            let genres = parse_genres_field(genre.as_deref(), raw_genres.as_deref());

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
                genre,
                genres,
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
            if let Ok(mut t) = r {
                if user_liked_ids.contains(&t.id) {
                    t.liked = true;
                }
                tracks.push(t);
            }
        }
        Ok(tracks)
    }

    fn table_exists(&self, table: &str) -> bool {
        self.conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1 LIMIT 1",
                params![table],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    pub fn load_primary_user(&self) -> Option<UserProfile> {
        if !self.table_exists("users") {
            return None;
        }
        let cols = self.table_columns("users").ok()?;
        let name_col = if cols.contains("display_name") && cols.contains("username") {
            "COALESCE(NULLIF(display_name, ''), username, 'Listener')"
        } else if cols.contains("username") {
            "COALESCE(username, 'Listener')"
        } else {
            return None;
        };
        let avatar_col = if cols.contains("avatar_path") {
            "avatar_path"
        } else {
            "NULL"
        };
        let sql = format!("SELECT id, {name_col}, {avatar_col} FROM users ORDER BY rowid ASC LIMIT 1");
        self.conn
            .query_row(&sql, [], |r| {
                let id: String = r.get(0)?;
                let username: String = r.get(1)?;
                let raw_avatar: Option<String> = r.get(2)?;
                Ok(UserProfile {
                    id,
                    username,
                    avatar_path: raw_avatar
                        .filter(|s| !s.trim().is_empty())
                        .map(|p| self.resolve_artwork_path(&p)),
                })
            })
            .optional()
            .ok()
            .flatten()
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
        // Also keep Electron's `user_likes` table synced when present
        if self.table_exists("user_likes") {
            let uid = self
                .load_primary_user()
                .map(|u| u.id)
                .unwrap_or_else(|| "guest".to_string());
            if liked {
                let _ = self.conn.execute(
                    "INSERT OR IGNORE INTO user_likes (user_id, track_id, liked_at) VALUES (?1, ?2, unixepoch())",
                    params![uid, track_id],
                );
            } else {
                let _ = self.conn.execute(
                    "DELETE FROM user_likes WHERE track_id = ?1",
                    params![track_id],
                );
            }
        }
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
        let has_sync_table: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='playlist_sync')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(false);

        let sql = if has_sync_table {
            "SELECT p.id, p.name, p.description, p.cover_path, p.smart_rules, \
                    s.url, s.platform, s.synced_at \
             FROM playlists p \
             LEFT JOIN playlist_sync s ON s.playlist_id = p.id \
             ORDER BY p.created_at DESC, p.name ASC"
        } else {
            "SELECT id, name, description, cover_path, NULL, NULL, NULL, NULL \
             FROM playlists ORDER BY created_at DESC, name ASC"
        };

        let mut stmt = self.conn.prepare(sql)?;
        let mut playlists: Vec<Playlist> = stmt
            .query_map([], |row| {
                Ok(Playlist {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    cover_path: row.get(3)?,
                    smart_rules: row.get(4)?,
                    sync_url: row.get(5)?,
                    sync_platform: row.get(6)?,
                    synced_at: row.get(7)?,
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
            smart_rules: None,
            sync_url: None,
            sync_platform: None,
            synced_at: None,
            track_ids: Vec::new(),
        })
    }

    pub fn update_playlist_details(
        &self,
        playlist_id: &str,
        name: &str,
        description: Option<&str>,
        cover_path: Option<Option<&str>>,
    ) -> Result<()> {
        match cover_path {
            Some(cp) => {
                self.conn.execute(
                    "UPDATE playlists SET name = ?1, description = ?2, cover_path = ?3 WHERE id = ?4",
                    params![name, description, cp, playlist_id],
                )?;
            }
            None => {
                self.conn.execute(
                    "UPDATE playlists SET name = ?1, description = ?2 WHERE id = ?3",
                    params![name, description, playlist_id],
                )?;
            }
        }
        Ok(())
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

    pub fn delete_lyrics_cache_entry(&self, track_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM lyrics_cache WHERE track_id = ?1",
            params![track_id],
        )?;
        Ok(())
    }

    pub fn ensure_music_video_tables(&self) -> Result<()> {
        self.conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS downloaded_music_videos (
                video_id TEXT NOT NULL,
                height INTEGER NOT NULL,
                file_path TEXT NOT NULL,
                video_json TEXT NOT NULL,
                downloaded_at INTEGER NOT NULL,
                PRIMARY KEY (video_id, height)
            );
            CREATE TABLE IF NOT EXISTS saved_music_videos (
                track_id TEXT PRIMARY KEY,
                added_at INTEGER NOT NULL,
                video_json TEXT NOT NULL
            );
            "#,
        )?;
        Ok(())
    }

    pub fn load_downloaded_music_videos(&self) -> Vec<crate::music_video::DownloadedMusicVideo> {
        if !self.table_exists("downloaded_music_videos") {
            return Vec::new();
        }
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT video_id, height, file_path, video_json, downloaded_at FROM downloaded_music_videos ORDER BY downloaded_at DESC",
        ) else {
            return Vec::new();
        };
        let rows = match stmt.query_map([], |r| {
            let video_id: String = r.get(0)?;
            let height: i64 = r.get(1)?;
            let file_path: String = r.get(2)?;
            let video_json: String = r.get(3)?;
            let downloaded_at: i64 = r.get(4)?;
            Ok((video_id, height, file_path, video_json, downloaded_at))
        }) {
            Ok(it) => it,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok())
            .filter_map(|(video_id, height, file_path, video_json, downloaded_at)| {
                let meta: crate::music_video::MusicVideoMeta =
                    serde_json::from_str(&video_json).ok()?;
                Some(crate::music_video::DownloadedMusicVideo {
                    video_id,
                    height: height.max(0) as u32,
                    file_path,
                    meta,
                    downloaded_at,
                })
            })
            .collect()
    }

    pub fn load_saved_music_videos(&self) -> Vec<crate::music_video::SavedMusicVideo> {
        if !self.table_exists("saved_music_videos") {
            return Vec::new();
        }
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT track_id, added_at, video_json FROM saved_music_videos ORDER BY added_at DESC",
        ) else {
            return Vec::new();
        };
        let rows = match stmt.query_map([], |r| {
            let track_id: String = r.get(0)?;
            let added_at: i64 = r.get(1)?;
            let video_json: String = r.get(2)?;
            Ok((track_id, added_at, video_json))
        }) {
            Ok(it) => it,
            Err(_) => return Vec::new(),
        };
        rows.filter_map(|r| r.ok())
            .filter_map(|(track_id, added_at, video_json)| {
                let meta: crate::music_video::MusicVideoMeta =
                    serde_json::from_str(&video_json).ok()?;
                Some(crate::music_video::SavedMusicVideo {
                    track_id,
                    added_at,
                    meta,
                })
            })
            .collect()
    }

    pub fn upsert_downloaded_music_video(
        &self,
        vid: &crate::music_video::DownloadedMusicVideo,
    ) -> Result<()> {
        self.ensure_music_video_tables()?;
        let json = serde_json::to_string(&vid.meta)?;
        self.conn.execute(
            "INSERT INTO downloaded_music_videos (video_id, height, file_path, video_json, downloaded_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(video_id, height) DO UPDATE SET
               file_path = excluded.file_path,
               video_json = excluded.video_json,
               downloaded_at = excluded.downloaded_at",
            params![vid.video_id, vid.height as i64, vid.file_path, json, vid.downloaded_at],
        )?;
        Ok(())
    }

    pub fn save_music_video(
        &self,
        track_id: &str,
        meta: &crate::music_video::MusicVideoMeta,
    ) -> Result<()> {
        self.ensure_music_video_tables()?;
        let json = serde_json::to_string(meta)?;
        let now = chrono::Utc::now().timestamp_millis();
        self.conn.execute(
            "INSERT INTO saved_music_videos (track_id, added_at, video_json)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(track_id) DO UPDATE SET
               added_at = excluded.added_at,
               video_json = excluded.video_json",
            params![track_id, now, json],
        )?;
        Ok(())
    }

    pub fn remove_saved_music_video(&self, track_id: &str) -> Result<()> {
        if self.table_exists("saved_music_videos") {
            self.conn.execute(
                "DELETE FROM saved_music_videos WHERE track_id = ?1",
                params![track_id],
            )?;
        }
        Ok(())
    }

    pub fn delete_downloaded_music_video(&self, video_id: &str, height: u32) -> Result<()> {
        if self.table_exists("downloaded_music_videos") {
            self.conn.execute(
                "DELETE FROM downloaded_music_videos WHERE video_id = ?1 AND height = ?2",
                params![video_id, height as i64],
            )?;
        }
        Ok(())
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

/// Parse both Electron's primary `genre` string and multi-genre `genres` column
/// (which may be a comma/semicolon-separated string or a JSON array of strings).
pub fn parse_genres_field(genre: Option<&str>, raw_genres: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |item: &str| {
        let trimmed = item.trim();
        if trimmed.is_empty() {
            return;
        }
        let key = trimmed.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    };

    if let Some(raw) = raw_genres.map(str::trim).filter(|s| !s.is_empty()) {
        if raw.starts_with('[') {
            if let Ok(arr) = serde_json::from_str::<Vec<String>>(raw) {
                for g in arr {
                    push(&g);
                }
            }
        } else {
            for part in raw.split([',', ';', '/']) {
                push(part);
            }
        }
    }
    if let Some(g) = genre.map(str::trim).filter(|s| !s.is_empty()) {
        for part in g.split([',', ';', '/']) {
            push(part);
        }
    }
    out
}

#[cfg(test)]
mod genre_tests {
    use super::*;
    use crate::library::LibraryIndex;

    #[test]
    fn parses_comma_json_and_dedups_genres() {
        let comma = parse_genres_field(Some("House"), Some("nu disco, house, french house"));
        assert_eq!(comma, vec!["nu disco", "house", "french house"]);

        let json = parse_genres_field(Some("J-Pop"), Some(r#"["j-r&b","anime","j-pop"]"#));
        assert_eq!(json, vec!["j-r&b", "anime", "j-pop"]);

        let empty = parse_genres_field(None, None);
        assert!(empty.is_empty());

        let t1 = Track {
            id: "1".into(),
            file_path: "a.flac".into(),
            title: "One".into(),
            artist: "Art".into(),
            album: "Alb".into(),
            album_artist: None,
            track_num: None,
            disc_num: None,
            year: None,
            genre: Some("House".into()),
            genres: comma,
            duration_secs: 180.0,
            artwork_path: None,
            bitrate_kbps: None,
            sample_rate: None,
            bit_depth: None,
            codec: None,
            lossless: true,
            atmos_verified: false,
            spectral_verdict: None,
            play_count: 0,
            liked: false,
            added_at: 0,
            quality_tier: QualityTier::Lossless,
        };
        let mut t2 = t1.clone();
        t2.id = "2".into();
        t2.genre = None;
        t2.genres = Vec::new();
        let lib = LibraryIndex::from_tracks(vec![t1, t2]);
        assert_eq!(lib.no_genre_track_indices, vec![1]);
        // Electron `genreList.js` groups subgenres ("french house", "nu disco") into canonical families.
        assert!(lib.genres.iter().any(|g| g.name == "Electronic"));
        assert!(!lib.genres.iter().any(|g| g.name.eq_ignore_ascii_case("french house")));
    }
}
