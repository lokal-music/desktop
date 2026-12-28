//! Lokal Link v2 wire-protocol parity with Electron (`electron/link/*`) and Lokal Mobile.
//!
//! Includes:
//! - Pure-Rust SHA-256 (FIPS 180-4) and HMAC-SHA256 (RFC 2104 / RFC 4231)
//! - Shared SQLite `LinkStore` matching Electron's exact tables (`link_meta`, `remote_devices`,
//!   `history_events`, `library_ops`, `link_tombstones`)
//! - 6-digit pairing codes (`lokal://pair?host=<ip>&port=<port>&id=<desktopId>&code=<code>`)
//!   with 120s TTL & IP rate-limiting (10/min)
//! - Zero-secret HMAC-SHA256 identity challenge proof matching `mobile/lib/services/link/link_identity.dart`
//! - RFC 6455 WebSocket framing & `{ v: 1, type, id, ts, body }` envelopes
//! - Best-effort mDNS responder advertising `_lokal._tcp.local` (PTR + SRV + TXT + A)

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const LINK_PROTO_VERSION: u8 = 1;
pub const LINK_MAX_PAYLOAD: usize = 1024 * 1024;
pub const LINK_MAX_BATCH: usize = 250;
pub const MDNS_SERVICE: &str = "_lokal._tcp.local";
const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Pure-Rust FIPS 180-4 SHA-256 & RFC 2104 HMAC-SHA256 (zero new dependencies)
// ---------------------------------------------------------------------------

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(((data.len() + 9 + 63) / 64) * 64);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0f) as usize] as char);
    }
    s
}

pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for i in (0..bytes.len()).step_by(2) {
        let hi = (bytes[i] as char).to_digit(16)?;
        let lo = (bytes[i + 1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex_encode(&sha256(data))
}

pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        key_block[..32].copy_from_slice(&sha256(key));
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + msg.len());
    let mut outer = Vec::with_capacity(64 + 32);
    for b in key_block {
        inner.push(b ^ 0x36);
        outer.push(b ^ 0x5c);
    }
    inner.extend_from_slice(msg);
    let inner_hash = sha256(&inner);
    outer.extend_from_slice(&inner_hash);
    sha256(&outer)
}

pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    hex_encode(&hmac_sha256(key, msg))
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 0x3f) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 0x3f) as usize] as char } else { '=' });
    }
    out
}

pub fn base64url_encode(input: &[u8]) -> String {
    base64_encode(input)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_string()
}

pub fn random_token_32() -> String {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    base64url_encode(&bytes)
}

fn valid_device_id(id: &str) -> bool {
    (8..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_challenge_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn sanitize_device_name(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(100)
        .collect()
}

// ---------------------------------------------------------------------------
// Pairing, Identity & Device Records (shared SQLite schema with Electron)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingSession {
    pub code: String,
    pub expires_at_ms: u64,
    pub desktop_id: String,
    pub uri: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub user_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDeviceRecord {
    pub id: String,
    pub name: String,
    pub reported_name: String,
    pub custom_name: String,
    pub created: i64,
    pub last_seen: i64,
    pub revoked: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PairResult {
    pub token: String,
    #[serde(rename = "desktopId")]
    pub desktop_id: String,
    pub user: serde_json::Value,
    pub name: String,
    pub platform: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct IdentityProof {
    #[serde(rename = "desktopId")]
    pub desktop_id: String,
    #[serde(rename = "userId")]
    pub user_id: String,
    pub proof: String,
}

#[derive(Debug, Clone)]
pub struct UserProfileInfo {
    pub id: String,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_path: Option<String>,
}

struct ActivePairing {
    code: String,
    user_id: String,
    expires_at_ms: u64,
    uri: String,
}

struct AttemptWindow {
    count: u32,
    until_ms: u64,
}

struct LinkStoreInner {
    conn: Connection,
    desktop_id: String,
    pairing: Option<ActivePairing>,
    attempts: HashMap<String, AttemptWindow>,
}

#[derive(Clone)]
pub struct LinkStore {
    inner: Arc<Mutex<LinkStoreInner>>,
}

impl LinkStore {
    pub fn open(db_path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(db_path)?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "busy_timeout", 5000);
        Self::from_conn(conn)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::from_conn(Connection::open_in_memory()?)
    }

    fn from_conn(conn: Connection) -> rusqlite::Result<Self> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS link_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS remote_devices (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                token_hash TEXT NOT NULL UNIQUE,
                user_id TEXT NOT NULL,
                created INTEGER NOT NULL,
                last_seen INTEGER NOT NULL,
                revoked INTEGER NOT NULL DEFAULT 0,
                custom_name TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS history_events (
                cursor INTEGER PRIMARY KEY AUTOINCREMENT,
                event_id TEXT NOT NULL UNIQUE,
                user_id TEXT NOT NULL,
                device_id TEXT NOT NULL,
                track_key TEXT NOT NULL,
                file_hash TEXT,
                played_at INTEGER NOT NULL,
                ms_played INTEGER NOT NULL,
                source TEXT NOT NULL,
                track_json TEXT NOT NULL DEFAULT '{}'
            );
            CREATE TABLE IF NOT EXISTS library_ops (
                cursor INTEGER PRIMARY KEY AUTOINCREMENT,
                op_id TEXT NOT NULL UNIQUE,
                user_id TEXT NOT NULL,
                device_id TEXT NOT NULL,
                hlc TEXT NOT NULL,
                entity TEXT NOT NULL,
                entity_id TEXT NOT NULL,
                op TEXT NOT NULL,
                fields_json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS link_tombstones (
                user_id TEXT NOT NULL,
                entity TEXT NOT NULL,
                entity_id TEXT NOT NULL,
                hlc TEXT NOT NULL,
                device_id TEXT NOT NULL,
                op_id TEXT NOT NULL,
                PRIMARY KEY(user_id, entity, entity_id)
            );
            CREATE INDEX IF NOT EXISTS link_history_user_cursor ON history_events(user_id, cursor);
            CREATE INDEX IF NOT EXISTS link_ops_user_cursor ON library_ops(user_id, cursor);
            "#,
        )?;
        // Upgrade older Electron DBs missing custom_name column
        let has_custom: bool = conn
            .prepare("PRAGMA table_info(remote_devices)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(|r| r.ok())
            .any(|name| name == "custom_name");
        if !has_custom {
            let _ = conn.execute(
                "ALTER TABLE remote_devices ADD COLUMN custom_name TEXT NOT NULL DEFAULT ''",
                [],
            );
        }

        let desktop_id: String = match conn
            .query_row(
                "SELECT value FROM link_meta WHERE key = 'device_id'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            Some(id) if !id.trim().is_empty() => id,
            _ => {
                let id = uuid::Uuid::new_v4().to_string();
                conn.execute(
                    "INSERT OR REPLACE INTO link_meta (key, value) VALUES ('device_id', ?1)",
                    params![id],
                )?;
                id
            }
        };

        Ok(Self {
            inner: Arc::new(Mutex::new(LinkStoreInner {
                conn,
                desktop_id,
                pairing: None,
                attempts: HashMap::new(),
            })),
        })
    }

    pub fn desktop_id(&self) -> String {
        self.inner.lock().desktop_id.clone()
    }

    pub fn create_pairing(&self, user_id: &str, host: &str, port: u16) -> PairingSession {
        let code = crate::settings::generate_pairing_pin();
        let expires_at_ms = now_ms() + 120_000;
        let mut guard = self.inner.lock();
        let desktop_id = guard.desktop_id.clone();
        let uri = format!(
            "lokal://pair?host={}&port={}&id={}&code={}",
            url_encode(host),
            port,
            url_encode(&desktop_id),
            code
        );
        guard.pairing = Some(ActivePairing {
            code: code.clone(),
            user_id: user_id.to_string(),
            expires_at_ms,
            uri: uri.clone(),
        });
        PairingSession {
            code,
            expires_at_ms,
            desktop_id,
            uri,
        }
    }

    pub fn active_pairing(&self) -> Option<PairingSession> {
        let mut guard = self.inner.lock();
        let now = now_ms();
        let expired = guard
            .pairing
            .as_ref()
            .is_some_and(|p| p.expires_at_ms <= now);
        if expired {
            guard.pairing = None;
            return None;
        }
        guard.pairing.as_ref().map(|p| PairingSession {
            code: p.code.clone(),
            expires_at_ms: p.expires_at_ms,
            desktop_id: guard.desktop_id.clone(),
            uri: p.uri.clone(),
        })
    }

    pub fn pair(
        &self,
        code: &str,
        device_id: &str,
        device_name: &str,
        remote_addr: &str,
        desktop_name: &str,
    ) -> Result<PairResult, (u16, &'static str)> {
        let mut guard = self.inner.lock();
        let now = now_ms();
        guard.attempts.retain(|_, v| v.until_ms > now);
        let entry = guard
            .attempts
            .entry(remote_addr.to_string())
            .or_insert(AttemptWindow {
                count: 0,
                until_ms: now + 60_000,
            });
        entry.count += 1;
        if entry.count > 10 {
            return Err((429, "Too many pairing attempts. Try again shortly."));
        }

        let Some(ref pairing) = guard.pairing else {
            return Err((401, "Pairing code is invalid or expired."));
        };
        if pairing.expires_at_ms <= now || !constant_time_eq(pairing.code.as_bytes(), code.trim().as_bytes()) {
            return Err((401, "Pairing code is invalid or expired."));
        }
        let clean_id = device_id.trim();
        let clean_name = sanitize_device_name(device_name);
        if !valid_device_id(clean_id) || clean_name.is_empty() {
            return Err((400, "A device ID and name are required."));
        }

        let user_id = pairing.user_id.clone();
        let desktop_id = guard.desktop_id.clone();
        let token = random_token_32();
        let token_hash = sha256_hex(token.as_bytes());
        let ts = now as i64;

        let res = guard.conn.execute(
            r#"
            INSERT INTO remote_devices (id, name, token_hash, user_id, created, last_seen, revoked, custom_name)
            VALUES (?1, ?2, ?3, ?4, ?5, ?5, 0, '')
            ON CONFLICT(id) DO UPDATE SET
                custom_name = CASE WHEN remote_devices.user_id = excluded.user_id THEN remote_devices.custom_name ELSE '' END,
                name = excluded.name,
                token_hash = excluded.token_hash,
                user_id = excluded.user_id,
                created = excluded.created,
                last_seen = excluded.last_seen,
                revoked = 0
            "#,
            params![clean_id, clean_name, token_hash, user_id, ts],
        );
        if res.is_err() {
            return Err((500, "Could not save paired device."));
        }
        guard.pairing = None;
        Ok(PairResult {
            token,
            desktop_id,
            user: serde_json::json!({ "id": user_id }),
            name: desktop_name.to_string(),
            platform: "win32",
        })
    }

    pub fn authenticate(&self, token: &str) -> Option<PairedDevice> {
        let trimmed = token.trim();
        if trimmed.len() < 16 || trimmed.len() > 512 {
            return None;
        }
        let hash = sha256_hex(trimmed.as_bytes());
        let guard = self.inner.lock();
        guard
            .conn
            .query_row(
                "SELECT id, name, user_id FROM remote_devices WHERE token_hash = ?1 AND revoked = 0",
                params![hash],
                |row| {
                    Ok(PairedDevice {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        user_id: row.get(2)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    /// Zero-secret HMAC-SHA256 identity challenge proof matching
    /// `mobile/lib/services/link/link_identity.dart` and `electron/link/store.js`.
    pub fn identity(
        &self,
        device_id: &str,
        challenge: &str,
        active_user_id: &str,
    ) -> Result<IdentityProof, (u16, &'static str)> {
        if !valid_device_id(device_id) || !valid_challenge_hex(challenge) {
            return Err((400, "Invalid identity challenge."));
        }
        let guard = self.inner.lock();
        let row: Option<(String, String)> = guard
            .conn
            .query_row(
                "SELECT token_hash, user_id FROM remote_devices WHERE id = ?1 AND revoked = 0",
                params![device_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        let Some((token_hash, user_id)) = row else {
            return Err((401, "Pairing is unavailable for this profile."));
        };
        if user_id != active_user_id {
            return Err((401, "Pairing is unavailable for this profile."));
        }
        let key_bytes = hex_decode(&token_hash).ok_or((500, "Corrupt device verifier."))?;
        let msg = serde_json::json!([
            "lokal-link-identity-v1",
            challenge,
            guard.desktop_id,
            device_id,
            user_id,
        ])
        .to_string();
        let proof = hmac_sha256_hex(&key_bytes, msg.as_bytes());
        Ok(IdentityProof {
            desktop_id: guard.desktop_id.clone(),
            user_id,
            proof,
        })
    }

    pub fn list_devices(&self, user_id: &str) -> Vec<PairedDeviceRecord> {
        let guard = self.inner.lock();
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT id, COALESCE(NULLIF(custom_name,''), name), name, custom_name, created, last_seen, revoked
             FROM remote_devices WHERE user_id = ?1 ORDER BY created DESC",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![user_id], |row| {
            Ok(PairedDeviceRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                reported_name: row.get(2)?,
                custom_name: row.get(3)?,
                created: row.get(4)?,
                last_seen: row.get(5)?,
                revoked: row.get::<_, i64>(6)? != 0,
                connected: false,
            })
        })
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    pub fn has_paired_devices(&self) -> bool {
        let guard = self.inner.lock();
        guard
            .conn
            .query_row(
                "SELECT 1 FROM remote_devices WHERE revoked = 0 LIMIT 1",
                [],
                |_| Ok(true),
            )
            .optional()
            .ok()
            .flatten()
            .unwrap_or(false)
    }

    pub fn revoke_device(&self, id: &str, user_id: &str) -> bool {
        let guard = self.inner.lock();
        guard
            .conn
            .execute(
                "UPDATE remote_devices SET revoked = 1 WHERE id = ?1 AND user_id = ?2",
                params![id, user_id],
            )
            .map(|n| n > 0)
            .unwrap_or(false)
    }

    pub fn touch_device(&self, id: &str) {
        let guard = self.inner.lock();
        let _ = guard.conn.execute(
            "UPDATE remote_devices SET last_seen = ?1 WHERE id = ?2",
            params![now_ms() as i64, id],
        );
    }

    pub fn update_device_name(&self, id: &str, user_id: &str, raw_name: &str) {
        let name = sanitize_device_name(raw_name);
        if name.is_empty() {
            return;
        }
        let guard = self.inner.lock();
        let _ = guard.conn.execute(
            "UPDATE remote_devices SET name = ?1 WHERE id = ?2 AND user_id = ?3 AND revoked = 0",
            params![name, id, user_id],
        );
    }

    pub fn sync_counts(&self, user_id: &str) -> (i64, i64) {
        let guard = self.inner.lock();
        let hist: i64 = guard
            .conn
            .query_row(
                "SELECT COUNT(*) FROM history_events WHERE user_id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let ops: i64 = guard
            .conn
            .query_row(
                "SELECT COUNT(*) FROM library_ops WHERE user_id = ?1",
                params![user_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        (hist, ops)
    }

    pub fn pull_history(&self, user_id: &str, cursor: i64) -> serde_json::Value {
        let after = cursor.max(0);
        let guard = self.inner.lock();
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT cursor, event_id, device_id, track_key, file_hash, played_at, ms_played, source, track_json
             FROM history_events WHERE user_id = ?1 AND cursor > ?2 ORDER BY cursor LIMIT ?3",
        ) else {
            return serde_json::json!({ "items": [], "cursor": after, "hasMore": false });
        };
        let mut items = Vec::new();
        let mut last_cursor = after;
        let mut raw_count = 0usize;
        if let Ok(rows) = stmt.query_map(params![user_id, after, LINK_MAX_BATCH as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                serde_json::json!({
                    "cursor": r.get::<_, i64>(0)?,
                    "event_id": r.get::<_, String>(1)?,
                    "device_id": r.get::<_, String>(2)?,
                    "track_key": r.get::<_, String>(3)?,
                    "file_hash": r.get::<_, Option<String>>(4)?,
                    "played_at": r.get::<_, i64>(5)?,
                    "ms_played": r.get::<_, i64>(6)?,
                    "source": r.get::<_, String>(7)?,
                    "track_json": r.get::<_, String>(8)?,
                }),
            ))
        }) {
            for row in rows.flatten() {
                raw_count += 1;
                last_cursor = row.0;
                items.push(row.1);
            }
        }
        serde_json::json!({
            "items": items,
            "cursor": last_cursor,
            "hasMore": raw_count == LINK_MAX_BATCH,
        })
    }

    pub fn push_history(&self, items: &[serde_json::Value], user_id: &str, device_id: &str) -> usize {
        let guard = self.inner.lock();
        let mut accepted = 0usize;
        for item in items.iter().take(LINK_MAX_BATCH) {
            let Some(event_id) = item.get("event_id").and_then(|v| v.as_str()) else { continue };
            let Some(track_key) = item.get("track_key").and_then(|v| v.as_str()) else { continue };
            let played_at = item.get("played_at").and_then(|v| v.as_i64()).unwrap_or(0);
            let ms_played = item.get("ms_played").and_then(|v| v.as_i64()).unwrap_or(0);
            let file_hash = item.get("file_hash").and_then(|v| v.as_str());
            let source = item.get("source").and_then(|v| v.as_str()).unwrap_or("mobile");
            let track_json = item
                .get("track_json")
                .and_then(|v| v.as_str())
                .unwrap_or("{}");
            if let Ok(n) = guard.conn.execute(
                "INSERT OR IGNORE INTO history_events (event_id, user_id, device_id, track_key, file_hash, played_at, ms_played, source, track_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![event_id, user_id, device_id, track_key, file_hash, played_at, ms_played, source, track_json],
            ) {
                accepted += n;
            }
        }
        accepted
    }

    pub fn pull_library_ops(&self, user_id: &str, cursor: i64, track_lifecycle: bool) -> serde_json::Value {
        let after = cursor.max(0);
        let guard = self.inner.lock();
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT cursor, op_id, device_id, hlc, entity, entity_id, op, fields_json
             FROM library_ops WHERE user_id = ?1 AND cursor > ?2 ORDER BY cursor LIMIT ?3",
        ) else {
            return serde_json::json!({ "items": [], "cursor": after, "hasMore": false });
        };
        let mut items = Vec::new();
        let mut last_cursor = after;
        let mut raw_count = 0usize;
        if let Ok(rows) = stmt.query_map(params![user_id, after, LINK_MAX_BATCH as i64], |r| {
            let op_name: String = r.get(6)?;
            Ok((
                r.get::<_, i64>(0)?,
                op_name.clone(),
                serde_json::json!({
                    "cursor": r.get::<_, i64>(0)?,
                    "op_id": r.get::<_, String>(1)?,
                    "device_id": r.get::<_, String>(2)?,
                    "hlc": r.get::<_, String>(3)?,
                    "entity": r.get::<_, String>(4)?,
                    "entity_id": r.get::<_, String>(5)?,
                    "op": op_name,
                    "fields_json": r.get::<_, String>(7)?,
                }),
            ))
        }) {
            for row in rows.flatten() {
                raw_count += 1;
                last_cursor = row.0;
                if !track_lifecycle && matches!(row.1.as_str(), "track.delete" | "track.deduplicate") {
                    continue;
                }
                items.push(row.2);
            }
        }
        serde_json::json!({
            "items": items,
            "cursor": last_cursor,
            "hasMore": raw_count == LINK_MAX_BATCH,
        })
    }

    pub fn push_library_ops(&self, items: &[serde_json::Value], user_id: &str, device_id: &str) -> usize {
        let guard = self.inner.lock();
        let mut accepted = 0usize;
        for item in items.iter().take(LINK_MAX_BATCH) {
            let Some(op_id) = item.get("op_id").and_then(|v| v.as_str()) else { continue };
            let Some(entity) = item.get("entity").and_then(|v| v.as_str()) else { continue };
            let Some(entity_id) = item.get("entity_id").and_then(|v| v.as_str()) else { continue };
            let Some(op) = item.get("op").and_then(|v| v.as_str()) else { continue };
            let hlc = item.get("hlc").and_then(|v| v.as_str()).unwrap_or("");
            let fields_json = item
                .get("fields_json")
                .and_then(|v| v.as_str())
                .unwrap_or("{}");
            if let Ok(n) = guard.conn.execute(
                "INSERT OR IGNORE INTO library_ops (op_id, user_id, device_id, hlc, entity, entity_id, op, fields_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![op_id, user_id, device_id, hlc, entity, entity_id, op, fields_json],
            ) {
                accepted += n;
            }
        }
        accepted
    }

    pub fn load_user_profile(&self, user_id: &str) -> Option<UserProfileInfo> {
        let guard = self.inner.lock();
        guard
            .conn
            .query_row(
                "SELECT id, username, display_name, avatar_path FROM users WHERE id = ?1",
                params![user_id],
                |r| {
                    Ok(UserProfileInfo {
                        id: r.get(0)?,
                        username: r.get(1)?,
                        display_name: r.get(2)?,
                        avatar_path: r.get(3)?,
                    })
                },
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn export_cached_lyrics(&self, ids: &[String]) -> Vec<serde_json::Value> {
        let guard = self.inner.lock();
        let mut out = Vec::new();
        for id in ids.iter().take(50) {
            let row: Option<(String, String, Option<String>)> = guard
                .conn
                .query_row(
                    "SELECT content, lyrics_type, source FROM lyrics_cache WHERE track_id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .ok()
                .flatten();
            if let Some((content, ltype, source)) = row {
                let synced = ltype.eq_ignore_ascii_case("synced") || ltype.eq_ignore_ascii_case("word");
                out.push(serde_json::json!({
                    "id": id,
                    "lyrics": {
                        "content": content,
                        "type": ltype,
                        "synced": synced,
                        "source": source.unwrap_or_else(|| "cache".to_string()),
                    }
                }));
            }
        }
        out
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// RFC 6455 WebSocket Framing & `{ v: 1, type, id, ts, body }` Envelopes
// ---------------------------------------------------------------------------

pub fn ws_accept_key(sec_websocket_key: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(sec_websocket_key.trim().as_bytes());
    hasher.update(WS_GUID.as_bytes());
    let digest = hasher.finalize();
    base64_encode(&digest)
}

pub fn ws_handshake_response(sec_websocket_key: &str) -> String {
    let accept = ws_accept_key(sec_websocket_key);
    format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    )
}

pub fn envelope(msg_type: &str, body: serde_json::Value, id: Option<&str>) -> String {
    let msg_id = id
        .map(|s| s.to_string())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    serde_json::json!({
        "v": LINK_PROTO_VERSION,
        "type": msg_type,
        "id": msg_id,
        "ts": now_ms(),
        "body": body,
    })
    .to_string()
}

#[derive(Debug, Clone, Deserialize)]
pub struct LinkEnvelope {
    pub v: u8,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub id: String,
    pub ts: f64,
    pub body: serde_json::Value,
}

pub fn decode_envelope(raw: &str) -> Result<LinkEnvelope, &'static str> {
    let env: LinkEnvelope = serde_json::from_str(raw).map_err(|_| "Invalid link message")?;
    if env.v != LINK_PROTO_VERSION || env.id.len() > 128 || !env.ts.is_finite() || !env.body.is_object() {
        return Err("Invalid link message");
    }
    Ok(env)
}

pub enum WsFrame {
    Text(String),
    Ping(Vec<u8>),
    Pong,
    Close,
}

pub fn ws_read_frame<R: Read>(reader: &mut R) -> std::io::Result<Option<WsFrame>> {
    let mut hdr = [0u8; 2];
    match reader.read_exact(&mut hdr) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
            return Ok(None);
        }
        Err(e) => return Err(e),
    }
    let opcode = hdr[0] & 0x0f;
    let masked = (hdr[1] & 0x80) != 0;
    let len_byte = hdr[1] & 0x7f;

    let payload_len: usize = match len_byte {
        0..=125 => len_byte as usize,
        126 => {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext)?;
            u16::from_be_bytes(ext) as usize
        }
        _ => {
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext)?;
            let l = u64::from_be_bytes(ext);
            if l > LINK_MAX_PAYLOAD as u64 {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "payload too large"));
            }
            l as usize
        }
    };
    if payload_len > LINK_MAX_PAYLOAD {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "payload too large"));
    }

    let mut mask = [0u8; 4];
    if masked {
        reader.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        reader.read_exact(&mut payload)?;
    }
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i & 3];
        }
    }

    Ok(Some(match opcode {
        0x01 => WsFrame::Text(String::from_utf8_lossy(&payload).to_string()),
        0x08 => WsFrame::Close,
        0x09 => WsFrame::Ping(payload),
        0x0a => WsFrame::Pong,
        _ => WsFrame::Pong,
    }))
}

fn ws_write_raw<W: Write>(writer: &mut W, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
    let mut hdr = Vec::with_capacity(10);
    hdr.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len <= 125 {
        hdr.push(len as u8);
    } else if len <= 65535 {
        hdr.push(126);
        hdr.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        hdr.push(127);
        hdr.extend_from_slice(&(len as u64).to_be_bytes());
    }
    writer.write_all(&hdr)?;
    if !payload.is_empty() {
        writer.write_all(payload)?;
    }
    writer.flush()
}

pub fn ws_write_text<W: Write>(writer: &mut W, text: &str) -> std::io::Result<()> {
    ws_write_raw(writer, 0x01, text.as_bytes())
}

pub fn ws_write_pong<W: Write>(writer: &mut W, payload: &[u8]) -> std::io::Result<()> {
    ws_write_raw(writer, 0x0a, payload)
}

pub fn ws_write_close<W: Write>(writer: &mut W, code: u16, reason: &str) -> std::io::Result<()> {
    let mut payload = Vec::with_capacity(2 + reason.len());
    payload.extend_from_slice(&code.to_be_bytes());
    payload.extend_from_slice(reason.as_bytes());
    ws_write_raw(writer, 0x08, &payload)
}

// ---------------------------------------------------------------------------
// RFC 6762 / 6763 mDNS Responder for `_lokal._tcp.local`
// ---------------------------------------------------------------------------

fn encode_dns_name(out: &mut Vec<u8>, name: &str) {
    for label in name.trim_end_matches('.').split('.') {
        let bytes = label.as_bytes();
        out.push(bytes.len().min(63) as u8);
        out.extend_from_slice(&bytes[..bytes.len().min(63)]);
    }
    out.push(0);
}

fn push_rr(out: &mut Vec<u8>, name: &str, rtype: u16, rclass: u16, ttl: u32, rdata: &[u8]) {
    encode_dns_name(out, name);
    out.extend_from_slice(&rtype.to_be_bytes());
    out.extend_from_slice(&rclass.to_be_bytes());
    out.extend_from_slice(&ttl.to_be_bytes());
    out.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
    out.extend_from_slice(rdata);
}

pub fn build_mdns_announce_packet(
    desktop_id: &str,
    device_name: &str,
    version: &str,
    ip: Ipv4Addr,
    port: u16,
    ttl: u32,
) -> Vec<u8> {
    let instance = format!("{desktop_id}.{MDNS_SERVICE}");
    let host = format!("lokal-{desktop_id}.local");

    let mut pkt = Vec::with_capacity(256);
    // DNS Header: ID=0, Flags=0x8400 (QR=1, AA=1), QD=0, AN=4, NS=0, AR=0
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0x8400u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&4u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());
    pkt.extend_from_slice(&0u16.to_be_bytes());

    // PTR _lokal._tcp.local -> <instance>
    let mut ptr_rdata = Vec::new();
    encode_dns_name(&mut ptr_rdata, &instance);
    push_rr(&mut pkt, MDNS_SERVICE, 12, 0x0001, ttl, &ptr_rdata);

    // SRV <instance> -> <host>:<port>
    let mut srv_rdata = Vec::new();
    srv_rdata.extend_from_slice(&0u16.to_be_bytes());
    srv_rdata.extend_from_slice(&0u16.to_be_bytes());
    srv_rdata.extend_from_slice(&port.to_be_bytes());
    encode_dns_name(&mut srv_rdata, &host);
    push_rr(&mut pkt, &instance, 33, 0x8001, ttl, &srv_rdata);

    // TXT <instance> -> id, name, v, proto=1
    let mut txt_rdata = Vec::new();
    for kv in [
        format!("id={desktop_id}"),
        format!("name={device_name}"),
        format!("v={version}"),
        "proto=1".to_string(),
    ] {
        let b = kv.as_bytes();
        let n = b.len().min(255);
        txt_rdata.push(n as u8);
        txt_rdata.extend_from_slice(&b[..n]);
    }
    push_rr(&mut pkt, &instance, 16, 0x8001, ttl, &txt_rdata);

    // A <host> -> ip
    push_rr(&mut pkt, &host, 1, 0x8001, ttl, &ip.octets());

    pkt
}

pub fn run_mdns_responder(
    stop: Arc<AtomicBool>,
    desktop_id: String,
    device_name: String,
    version: String,
    lan_ip: String,
    port: u16,
) {
    let Ok(ip) = lan_ip.parse::<Ipv4Addr>() else {
        return;
    };
    let Ok(sock) = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, MDNS_PORT)) else {
        // Port 5353 may already be held by Windows DNS Client or Electron; fail gracefully.
        return;
    };
    let _ = sock.join_multicast_v4(&MDNS_ADDR, &ip);
    let _ = sock.set_multicast_loop_v4(false);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));

    let dest = SocketAddrV4::new(MDNS_ADDR, MDNS_PORT);
    let announce = build_mdns_announce_packet(&desktop_id, &device_name, &version, ip, port, 120);
    let _ = sock.send_to(&announce, dest);

    let mut last_announce = std::time::Instant::now();
    let mut buf = [0u8; 1500];
    let service_needle = b"_lokal";

    while !stop.load(Ordering::Acquire) {
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            if n > 12 && (buf[2] & 0x80) == 0 {
                // DNS query containing `_lokal` or our desktop id
                let qslice = &buf[12..n];
                let hit = qslice
                    .windows(service_needle.len())
                    .any(|w| w.eq_ignore_ascii_case(service_needle))
                    || qslice
                        .windows(desktop_id.len().min(qslice.len()).max(1))
                        .any(|w| w.eq_ignore_ascii_case(desktop_id.as_bytes()));
                if hit {
                    let _ = sock.send_to(&announce, dest);
                }
            }
        }
        if last_announce.elapsed() >= Duration::from_secs(60) {
            let _ = sock.send_to(&announce, dest);
            last_announce = std::time::Instant::now();
        }
    }

    let goodbye = build_mdns_announce_packet(&desktop_id, &device_name, &version, ip, port, 0);
    let _ = sock.send_to(&goodbye, dest);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_and_hmac_match_rfc_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // RFC 4231 Test Case 2 (key = "Jefe", data = "what do ya want for nothing?")
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // RFC 6455 WebSocket accept key vector
        assert_eq!(
            ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn pair_identity_and_ws_protocol_roundtrip() {
        let store = LinkStore::open_in_memory().unwrap();
        let desktop_id = store.desktop_id();
        let pairing = store.create_pairing("user-1", "192.168.1.42", 3421);
        assert_eq!(pairing.code.len(), 6);
        assert!(pairing.uri.starts_with("lokal://pair?"));
        assert!(pairing.uri.contains("port=3421"));

        // Wrong code rejected
        assert_eq!(
            store.pair("000000", "phone-device-001", "Pixel 9", "192.168.1.99", "DESKTOP").unwrap_err().0,
            401
        );

        let paired = store
            .pair(&pairing.code, "phone-device-001", "Pixel 9", "192.168.1.99", "DESKTOP")
            .unwrap();
        assert_eq!(paired.desktop_id, desktop_id);
        assert_eq!(paired.platform, "win32");
        assert!(store.authenticate(&paired.token).is_some());

        // Single-use code cleared after successful pair
        assert!(store.active_pairing().is_none());

        // Zero-secret HMAC-SHA256 identity proof matches mobile/lib/services/link/link_identity.dart
        let challenge = "a".repeat(64);
        let proof = store.identity("phone-device-001", &challenge, "user-1").unwrap();
        let expected_key = sha256(paired.token.as_bytes());
        let expected_msg = serde_json::json!([
            "lokal-link-identity-v1",
            challenge,
            desktop_id,
            "phone-device-001",
            "user-1",
        ])
        .to_string();
        assert_eq!(proof.proof, hmac_sha256_hex(&expected_key, expected_msg.as_bytes()));

        // Wrong user rejected
        assert_eq!(
            store.identity("phone-device-001", &challenge, "other-user").unwrap_err().0,
            401
        );

        // Revocation invalidates token
        assert!(store.revoke_device("phone-device-001", "user-1"));
        assert!(store.authenticate(&paired.token).is_none());

        // Envelope roundtrip
        let raw = envelope("hello", serde_json::json!({ "proto": 1 }), Some("id-1"));
        let dec = decode_envelope(&raw).unwrap();
        assert_eq!(dec.v, 1);
        assert_eq!(dec.msg_type, "hello");
        assert_eq!(dec.id, "id-1");

        // mDNS packet contains service and proto=1
        let pkt = build_mdns_announce_packet(&desktop_id, "DESKTOP", "2.0.1", Ipv4Addr::new(192, 168, 1, 42), 3421, 120);
        assert!(pkt.windows(b"_lokal".len()).any(|w| w == b"_lokal"));
        assert!(pkt.windows(b"proto=1".len()).any(|w| w == b"proto=1"));
    }
}
