//! Personalized, anonymous Home greetings derived from recent play history.
//! 1:1 port of `src/homeGreeting.mjs`.

use crate::model::Track;
use crate::recap::PlayHistoryRow;
use chrono::{Datelike, Local, TimeZone, Timelike};
use std::collections::{HashMap, HashSet};

const CALM_GENRES: &[&str] = &[
    "ambient", "chill", "lo-fi", "lofi", "slowcore", "acoustic", "classical", "jazz",
    "dream pop", "downtempo", "instrumental", "new age", "soft rock",
];
const ENERGY_GENRES: &[&str] = &[
    "techno", "trance", "drum and bass", "dnb", "metal", "hardcore", "punk", "hardstyle",
    "dance", "edm", "breakbeat", "electro", "industrial",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeGreeting {
    pub headline: String,
    pub subheader: String,
}

fn genres_of(track: &Track) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    if let Some(raw) = &track.genre {
        for part in raw.split([',', ';', '|']) {
            let g = part.trim().to_ascii_lowercase();
            if !g.is_empty() && seen.insert(g.clone()) {
                out.push(g);
            }
        }
    }
    out
}

fn time_of_day_subheader(hour: u32) -> &'static str {
    if hour < 12 {
        "Ready for a fresh soundtrack?"
    } else if hour < 18 {
        "What sounds good this afternoon?"
    } else if hour < 23 {
        "Settling into your evening soundtrack?"
    } else {
        "Keeping the late hours company?"
    }
}

fn time_of_day_headline(hour: u32) -> &'static str {
    if hour < 12 {
        "Good morning"
    } else if hour < 18 {
        "Good afternoon"
    } else {
        "Good evening"
    }
}

pub fn personalized_home_messages(
    history: &[PlayHistoryRow],
    tracks_by_id: &HashMap<String, usize>,
    tracks: &[Track],
) -> HomeGreeting {
    let now = Local::now();
    let current_hour = now.hour();
    let now_secs = now.timestamp();

    let mut recent: Vec<&PlayHistoryRow> = history
        .iter()
        .filter(|h| h.played_at > 0 && h.played_at <= now_secs + 300)
        .collect();
    recent.sort_by(|a, b| b.played_at.cmp(&a.played_at));
    recent.truncate(40);

    if recent.len() < 5 {
        return HomeGreeting {
            headline: time_of_day_headline(current_hour).into(),
            subheader: time_of_day_subheader(current_hour).into(),
        };
    }

    // 1. Current repeat streak within last 8 plays
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for h in recent.iter().take(8) {
        *counts.entry(h.track_id.as_str()).or_default() += 1;
    }
    if counts.values().copied().max().unwrap_or(0) >= 3 {
        return HomeGreeting {
            headline: "On repeat".into(),
            subheader: "The repeat button has been getting a workout.".into(),
        };
    }

    // 2. Genre mood leaning
    let mut tagged = 0usize;
    let mut calm = 0usize;
    let mut energetic = 0usize;
    for h in &recent {
        if let Some(&idx) = tracks_by_id.get(&h.track_id) {
            let gs = genres_of(&tracks[idx]);
            if !gs.is_empty() {
                tagged += 1;
                if gs.iter().any(|g| CALM_GENRES.iter().any(|hint| g.contains(hint))) {
                    calm += 1;
                }
                if gs.iter().any(|g| ENERGY_GENRES.iter().any(|hint| g.contains(hint))) {
                    energetic += 1;
                }
            }
        }
    }
    if tagged >= 6 {
        if calm as f32 / tagged as f32 >= 0.55 {
            return HomeGreeting {
                headline: "Taking it easy".into(),
                subheader: "Your mellow side has been getting more play.".into(),
            };
        }
        if energetic as f32 / tagged as f32 >= 0.55 {
            return HomeGreeting {
                headline: "High energy".into(),
                subheader: "High-energy listening has been winning lately.".into(),
            };
        }
    }

    // 3. Time-of-day rhythm
    let timed: Vec<u32> = recent
        .iter()
        .take(30)
        .filter_map(|h| Local.timestamp_opt(h.played_at, 0).single().map(|dt| dt.hour()))
        .collect();
    if timed.len() >= 6 {
        let night = timed.iter().filter(|&&h| h >= 22 || h < 5).count();
        let morning = timed.iter().filter(|&&h| (5..9).contains(&h)).count();
        if night as f32 / timed.len() as f32 >= 0.5 {
            return HomeGreeting {
                headline: "Night owl".into(),
                subheader: "Your after-dark listening rhythm is holding steady.".into(),
            };
        }
        if morning as f32 / timed.len() as f32 >= 0.5 {
            return HomeGreeting {
                headline: "Early bird".into(),
                subheader: "You have a soundtrack for the early hours.".into(),
            };
        }
    }

    // 4. Active day streak in the last 7 days
    let seven_days_ago = now_secs - 7 * 86_400;
    let active_days: HashSet<(i32, u32)> = recent
        .iter()
        .filter(|h| h.played_at >= seven_days_ago)
        .filter_map(|h| {
            Local
                .timestamp_opt(h.played_at, 0)
                .single()
                .map(|dt| (dt.year(), dt.ordinal()))
        })
        .collect();
    if active_days.len() >= 4 {
        return HomeGreeting {
            headline: "In a groove".into(),
            subheader: "Your listening streak has some momentum.".into(),
        };
    }

    // 5. Artist variety
    let mut artists = Vec::new();
    let mut unique_artists = HashSet::new();
    for h in &recent {
        if let Some(&idx) = tracks_by_id.get(&h.track_id) {
            let a = tracks[idx].artist.trim().to_ascii_lowercase();
            if !a.is_empty() {
                artists.push(a.clone());
                unique_artists.insert(a);
            }
        }
    }
    if artists.len() >= 8 && unique_artists.len() as f32 / artists.len() as f32 >= 0.8 {
        return HomeGreeting {
            headline: "Wide rotation".into(),
            subheader: "Lots of different sounds in your rotation lately.".into(),
        };
    }

    HomeGreeting {
        headline: time_of_day_headline(current_hour).into(),
        subheader: time_of_day_subheader(current_hour).into(),
    }
}
