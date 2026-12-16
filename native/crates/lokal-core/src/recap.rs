use crate::library::LibraryIndex;
use chrono::{DateTime, Local, TimeZone, Utc};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecapPeriod {
    Week,
    Month,
    Year,
    AllTime,
}

impl RecapPeriod {
    pub const ALL: [Self; 4] = [Self::Week, Self::Month, Self::Year, Self::AllTime];

    pub fn label(self) -> &'static str {
        match self {
            Self::Week => "This Week",
            Self::Month => "This Month",
            Self::Year => "This Year",
            Self::AllTime => "All Time",
        }
    }

    pub fn since_unix(self) -> Option<i64> {
        let now = Utc::now().timestamp();
        match self {
            Self::Week => Some(now - 7 * 86_400),
            Self::Month => Some(now - 30 * 86_400),
            Self::Year => Some(now - 365 * 86_400),
            Self::AllTime => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlayHistoryRow {
    pub track_id: String,
    pub seconds_played: u64,
    pub played_at: i64,
}

#[derive(Debug, Clone)]
pub struct RankedEntry {
    pub name: String,
    pub subtitle: String,
    pub plays: u64,
    pub minutes: f64,
    pub track_index: Option<usize>,
    pub artwork_path: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct RecapReport {
    pub total_plays: u64,
    pub total_minutes: f64,
    pub unique_tracks: usize,
    pub unique_artists: usize,
    pub top_tracks: Vec<RankedEntry>,
    pub top_artists: Vec<RankedEntry>,
    pub top_albums: Vec<RankedEntry>,
    pub top_genres: Vec<RankedEntry>,
    pub hourly_plays: [u64; 24],
    pub peak_hour: Option<usize>,
    pub recent_track_indices: Vec<usize>,
}

pub fn build_recap(
    rows: &[PlayHistoryRow],
    library: &LibraryIndex,
    period: RecapPeriod,
) -> RecapReport {
    let cutoff = period.since_unix();
    let mut report = RecapReport::default();

    let mut track_stats: HashMap<usize, (u64, u64)> = HashMap::new();
    let mut artist_stats: HashMap<String, (u64, u64, Option<String>)> = HashMap::new();
    let mut album_stats: HashMap<(String, String), (u64, u64, Option<String>)> = HashMap::new();
    let mut genre_stats: HashMap<String, (u64, u64)> = HashMap::new();
    let mut unique_tracks = HashSet::new();
    let mut unique_artists = HashSet::new();
    let mut recent_seen = HashSet::new();

    for row in rows {
        if let Some(min_ts) = cutoff {
            if row.played_at < min_ts {
                continue;
            }
        }
        let Some(&idx) = library.id_to_index.get(&row.track_id) else {
            continue;
        };
        let track = &library.tracks[idx];
        let secs = if row.seconds_played > 0 {
            row.seconds_played
        } else {
            track.duration_secs.max(30.0) as u64
        };

        report.total_plays += 1;
        report.total_minutes += secs as f64 / 60.0;
        unique_tracks.insert(idx);
        unique_artists.insert(track.artist.to_ascii_lowercase());

        if recent_seen.insert(idx) && report.recent_track_indices.len() < 30 {
            report.recent_track_indices.push(idx);
        }

        if let Some(dt_utc) = DateTime::from_timestamp(row.played_at, 0) {
            let local_dt = Local.from_utc_datetime(&dt_utc.naive_utc());
            let hr = local_dt.format("%H").to_string().parse::<usize>().unwrap_or(0) % 24;
            report.hourly_plays[hr] += 1;
        }

        let e = track_stats.entry(idx).or_insert((0, 0));
        e.0 += 1;
        e.1 += secs;

        let ae = artist_stats
            .entry(track.artist.clone())
            .or_insert_with(|| (0, 0, track.artwork_path.clone()));
        ae.0 += 1;
        ae.1 += secs;
        if ae.2.is_none() {
            ae.2 = track.artwork_path.clone();
        }

        let albe = album_stats
            .entry((track.album.clone(), track.artist.clone()))
            .or_insert_with(|| (0, 0, track.artwork_path.clone()));
        albe.0 += 1;
        albe.1 += secs;

        if let Some(ref g) = track.genre {
            for part in g.split([';', '/', ',']).map(str::trim).filter(|s| !s.is_empty()) {
                let ge = genre_stats.entry(part.to_string()).or_insert((0, 0));
                ge.0 += 1;
                ge.1 += secs;
            }
        }
    }

    // Fallback to track play_counts when play_history table is empty on fresh libraries
    if report.total_plays == 0 && period == RecapPeriod::AllTime {
        for (idx, track) in library.tracks.iter().enumerate() {
            if track.play_count == 0 {
                continue;
            }
            let plays = track.play_count as u64;
            let secs = (track.duration_secs.max(30.0) as u64) * plays;
            report.total_plays += plays;
            report.total_minutes += secs as f64 / 60.0;
            unique_tracks.insert(idx);
            unique_artists.insert(track.artist.to_ascii_lowercase());
            track_stats.insert(idx, (plays, secs));
            let ae = artist_stats
                .entry(track.artist.clone())
                .or_insert_with(|| (0, 0, track.artwork_path.clone()));
            ae.0 += plays;
            ae.1 += secs;
            let albe = album_stats
                .entry((track.album.clone(), track.artist.clone()))
                .or_insert_with(|| (0, 0, track.artwork_path.clone()));
            albe.0 += plays;
            albe.1 += secs;
            if let Some(ref g) = track.genre {
                for part in g.split([';', '/', ',']).map(str::trim).filter(|s| !s.is_empty()) {
                    let ge = genre_stats.entry(part.to_string()).or_insert((0, 0));
                    ge.0 += plays;
                    ge.1 += secs;
                }
            }
        }
    }

    report.unique_tracks = unique_tracks.len();
    report.unique_artists = unique_artists.len();
    report.peak_hour = report
        .hourly_plays
        .iter()
        .enumerate()
        .max_by_key(|&(_, &c)| c)
        .and_then(|(h, &c)| (c > 0).then_some(h));

    let mut top_tracks: Vec<RankedEntry> = track_stats
        .into_iter()
        .map(|(idx, (plays, secs))| {
            let t = &library.tracks[idx];
            RankedEntry {
                name: t.title.clone(),
                subtitle: t.artist.clone(),
                plays,
                minutes: secs as f64 / 60.0,
                track_index: Some(idx),
                artwork_path: t.artwork_path.clone(),
            }
        })
        .collect();
    top_tracks.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.minutes.total_cmp(&a.minutes)));
    top_tracks.truncate(12);
    report.top_tracks = top_tracks;

    let mut top_artists: Vec<RankedEntry> = artist_stats
        .into_iter()
        .map(|(name, (plays, secs, art))| RankedEntry {
            name,
            subtitle: format!("{:.0} min", secs as f64 / 60.0),
            plays,
            minutes: secs as f64 / 60.0,
            track_index: None,
            artwork_path: art,
        })
        .collect();
    top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| b.minutes.total_cmp(&a.minutes)));
    top_artists.truncate(10);
    report.top_artists = top_artists;

    let mut top_albums: Vec<RankedEntry> = album_stats
        .into_iter()
        .map(|((album, artist), (plays, secs, art))| RankedEntry {
            name: album,
            subtitle: artist,
            plays,
            minutes: secs as f64 / 60.0,
            track_index: None,
            artwork_path: art,
        })
        .collect();
    top_albums.sort_by(|a, b| b.plays.cmp(&a.plays));
    top_albums.truncate(8);
    report.top_albums = top_albums;

    let mut top_genres: Vec<RankedEntry> = genre_stats
        .into_iter()
        .map(|(name, (plays, secs))| RankedEntry {
            name,
            subtitle: format!("{plays} plays"),
            plays,
            minutes: secs as f64 / 60.0,
            track_index: None,
            artwork_path: None,
        })
        .collect();
    top_genres.sort_by(|a, b| b.plays.cmp(&a.plays));
    top_genres.truncate(8);
    report.top_genres = top_genres;

    report
}
