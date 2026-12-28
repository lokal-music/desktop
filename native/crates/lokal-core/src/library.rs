use crate::model::{AlbumSummary, ArtistSummary, LibraryStats, MixCard, QualityTier, RgbColor, Track};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortOrder {
    RecentlyAdded,
    Title,
    Artist,
    Album,
    Quality,
    MostPlayed,
    Duration,
}

impl SortOrder {
    pub const ALL: [Self; 7] = [
        Self::RecentlyAdded,
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::Quality,
        Self::MostPlayed,
        Self::Duration,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RecentlyAdded => "Recently Added",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Quality => "Quality",
            Self::MostPlayed => "Most Played",
            Self::Duration => "Duration",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityFilter {
    All,
    HiRes,
    Lossless,
    High,
    Low,
    Suspect,
    Liked,
}

impl QualityFilter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::HiRes,
        Self::Lossless,
        Self::High,
        Self::Low,
        Self::Suspect,
        Self::Liked,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::HiRes => "Hi-Res",
            Self::Lossless => "Lossless",
            Self::High => "High",
            Self::Low => "Low",
            Self::Suspect => "Suspect",
            Self::Liked => "Liked",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GenreSummary {
    pub name: String,
    pub track_indices: Vec<usize>,
    pub artwork_path: Option<String>,
    pub total_duration_secs: f64,
}

#[derive(Debug, Default)]
pub struct LibraryIndex {
    pub tracks: Vec<Track>,
    pub id_to_index: HashMap<String, usize>,
    pub albums: Vec<AlbumSummary>,
    pub artists: Vec<ArtistSummary>,
    pub genres: Vec<GenreSummary>,
    pub no_genre_track_indices: Vec<usize>,
    pub mixes: Vec<MixCard>,
    pub stats: LibraryStats,
    /// Pre-lowercased search haystacks per track for sub-millisecond filtering at 50k+ tracks.
    search_haystacks: Vec<String>,
}

impl LibraryIndex {
    pub fn from_tracks(tracks: Vec<Track>) -> Self {
        let mut idx = Self {
            tracks,
            ..Default::default()
        };
        idx.rebuild_indexes();
        idx
    }

    pub fn rebuild_indexes(&mut self) {
        self.id_to_index.clear();
        self.search_haystacks.clear();
        self.search_haystacks.reserve(self.tracks.len());

        let mut stats = LibraryStats {
            total_tracks: self.tracks.len(),
            ..Default::default()
        };

        let mut album_map: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
        let mut artist_map: BTreeMap<String, Vec<usize>> = BTreeMap::new();

        for (i, t) in self.tracks.iter().enumerate() {
            self.id_to_index.insert(t.id.clone(), i);
            let joined_genres = if t.genres.is_empty() {
                t.genre.as_deref().unwrap_or("").to_ascii_lowercase()
            } else {
                t.genres.join(" ").to_ascii_lowercase()
            };
            self.search_haystacks.push(format!(
                "{}\0{}\0{}\0{}",
                t.title.to_ascii_lowercase(),
                t.artist.to_ascii_lowercase(),
                t.album.to_ascii_lowercase(),
                joined_genres
            ));

            stats.total_duration_secs += t.duration_secs.max(0.0);
            if t.liked {
                stats.liked_count += 1;
            }
            match t.quality_tier {
                QualityTier::Atmos => stats.atmos_count += 1,
                QualityTier::HiRes => stats.hires_count += 1,
                QualityTier::Lossless => stats.lossless_count += 1,
                QualityTier::High => stats.high_count += 1,
                QualityTier::Low => stats.low_count += 1,
                QualityTier::Suspect => stats.suspect_count += 1,
                QualityTier::Unknown => stats.unknown_count += 1,
            }

            let alb_artist = t.album_artist.as_deref().unwrap_or(&t.artist);
            album_map
                .entry((t.album.to_ascii_lowercase(), alb_artist.to_ascii_lowercase()))
                .or_default()
                .push(i);
            artist_map
                .entry(t.artist.to_ascii_lowercase())
                .or_default()
                .push(i);
        }

        let genre_inputs: Vec<(Option<&str>, &[String])> = self
            .tracks
            .iter()
            .map(|t| (t.genre.as_deref(), t.genres.as_slice()))
            .collect();
        let (genre_buckets, no_genre_track_indices) =
            crate::genre_taxonomy::build_genre_buckets(&genre_inputs);

        let mut albums: Vec<AlbumSummary> = album_map
            .into_values()
            .map(|mut indices| {
                indices.sort_by_key(|&i| {
                    let t = &self.tracks[i];
                    (
                        t.disc_num.unwrap_or(1),
                        t.track_num.unwrap_or(9999),
                        t.title.to_ascii_lowercase(),
                    )
                });
                let first = &self.tracks[indices[0]];
                let artwork_path = indices
                    .iter()
                    .find_map(|&i| self.tracks[i].artwork_path.clone());
                let total_duration_secs = indices
                    .iter()
                    .map(|&i| self.tracks[i].duration_secs.max(0.0))
                    .sum();
                let best_quality = indices
                    .iter()
                    .map(|&i| self.tracks[i].quality_tier)
                    .max_by_key(|q| q.rank())
                    .unwrap_or(QualityTier::Unknown);
                let added_at = indices
                    .iter()
                    .map(|&i| self.tracks[i].added_at)
                    .max()
                    .unwrap_or(0);
                let year = indices.iter().find_map(|&i| self.tracks[i].year);
                let release_kind =
                    crate::model::ReleaseKind::classify(indices.len(), total_duration_secs);

                AlbumSummary {
                    name: first.album.clone(),
                    artist: first
                        .album_artist
                        .clone()
                        .unwrap_or_else(|| first.artist.clone()),
                    year,
                    artwork_path,
                    track_indices: indices,
                    total_duration_secs,
                    best_quality,
                    release_kind,
                    added_at,
                }
            })
            .collect();
        albums.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));

        let mut artists: Vec<ArtistSummary> = artist_map
            .into_values()
            .map(|indices| {
                let name = self.tracks[indices[0]].artist.clone();
                let name_lc = name.to_ascii_lowercase();
                let album_set: HashSet<&str> =
                    indices.iter().map(|&i| self.tracks[i].album.as_str()).collect();
                let artwork_path = indices
                    .iter()
                    .find_map(|&i| self.tracks[i].artwork_path.clone());
                let total_plays = indices.iter().map(|&i| self.tracks[i].play_count).sum();
                let latest_added_at = indices
                    .iter()
                    .map(|&i| self.tracks[i].added_at)
                    .max()
                    .unwrap_or(0);
                let is_main_artist = indices.iter().any(|&i| {
                    let t = &self.tracks[i];
                    if let Some(ref aa) = t.album_artist {
                        let aa_lc = aa.to_ascii_lowercase();
                        if aa_lc == name_lc || aa_lc.starts_with(&format!("{name_lc},")) {
                            return true;
                        }
                    }
                    let primary = t
                        .artist
                        .split([',', ';'])
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    primary == name_lc && !name_lc.contains("feat.") && !name_lc.contains("ft.")
                });
                ArtistSummary {
                    name,
                    track_indices: indices,
                    album_count: album_set.len(),
                    artwork_path,
                    total_plays,
                    is_main_artist,
                    latest_added_at,
                }
            })
            .collect();
        artists.sort_by(|a, b| {
            b.track_indices
                .len()
                .cmp(&a.track_indices.len())
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });

        let mut genres: Vec<GenreSummary> = genre_buckets
            .into_iter()
            .map(|(name, indices)| {
                let artwork_path = indices
                    .iter()
                    .find_map(|&i| self.tracks[i].artwork_path.clone());
                let total_duration_secs = indices
                    .iter()
                    .map(|&i| self.tracks[i].duration_secs.max(0.0))
                    .sum();
                GenreSummary {
                    name,
                    track_indices: indices,
                    artwork_path,
                    total_duration_secs,
                }
            })
            .collect();
        genres.sort_by(|a, b| {
            b.track_indices
                .len()
                .cmp(&a.track_indices.len())
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });

        stats.total_albums = albums.len();
        stats.total_artists = artists.len();
        self.albums = albums;
        self.artists = artists;
        self.genres = genres;
        self.no_genre_track_indices = no_genre_track_indices;
        self.stats = stats;
        self.mixes = self.build_mixes();
    }

    fn build_mixes(&self) -> Vec<MixCard> {
        if self.tracks.is_empty() {
            return Vec::new();
        }
        let mut mixes = Vec::new();

        // 1. Daily Mix (balanced mix across artists)
        let mut daily = Vec::new();
        let mut seen_artists = HashSet::new();
        for (i, t) in self.tracks.iter().enumerate() {
            if seen_artists.insert(t.artist.to_ascii_lowercase()) {
                daily.push(i);
                if daily.len() >= 30 {
                    break;
                }
            }
        }
        if daily.len() < 15 {
            for i in 0..self.tracks.len() {
                if !daily.contains(&i) {
                    daily.push(i);
                    if daily.len() >= 25 {
                        break;
                    }
                }
            }
        }
        mixes.push(self.make_mix(
            "daily-mix",
            "Daily Mix",
            "Balanced blend from your library",
            daily,
            RgbColor { r: 232, g: 255, b: 87 },
        ));

        // 2. New Arrivals
        let mut arrivals: Vec<usize> = (0..self.tracks.len()).collect();
        arrivals.sort_by(|&a, &b| self.tracks[b].added_at.cmp(&self.tracks[a].added_at));
        arrivals.truncate(30);
        mixes.push(self.make_mix(
            "new-arrivals",
            "New Arrivals",
            "Latest additions to your collection",
            arrivals,
            RgbColor { r: 255, g: 159, b: 67 },
        ));

        // 3. Most Played
        let mut most_played: Vec<usize> = (0..self.tracks.len()).collect();
        most_played.sort_by(|&a, &b| {
            self.tracks[b]
                .play_count
                .cmp(&self.tracks[a].play_count)
                .then_with(|| self.tracks[b].liked.cmp(&self.tracks[a].liked))
        });
        most_played.truncate(30);
        mixes.push(self.make_mix(
            "most-played",
            "Most Played",
            "Your heavy rotation favorites",
            most_played,
            RgbColor { r: 124, g: 106, b: 255 },
        ));

        // 4. Lossless & Hi-Res Showcase
        let mut hires: Vec<usize> = (0..self.tracks.len())
            .filter(|&i| {
                matches!(
                    self.tracks[i].quality_tier,
                    QualityTier::Atmos | QualityTier::HiRes | QualityTier::Lossless
                )
            })
            .collect();
        hires.sort_by(|&a, &b| {
            self.tracks[b]
                .quality_tier
                .rank()
                .cmp(&self.tracks[a].quality_tier.rank())
                .then_with(|| self.tracks[b].sample_rate.cmp(&self.tracks[a].sample_rate))
        });
        hires.truncate(30);
        if !hires.is_empty() {
            mixes.push(self.make_mix(
                "lossless-showcase",
                "Audiophile Cuts",
                "Hi-Res & Lossless masters",
                hires,
                RgbColor { r: 88, g: 166, b: 255 },
            ));
        }

        // 5. Liked Essentials
        let liked: Vec<usize> = (0..self.tracks.len())
            .filter(|&i| self.tracks[i].liked)
            .take(40)
            .collect();
        if !liked.is_empty() {
            mixes.push(self.make_mix(
                "liked-essentials",
                "Liked Essentials",
                "Songs you hearted",
                liked,
                RgbColor { r: 255, g: 87, b: 87 },
            ));
        }

        mixes
    }

    fn make_mix(
        &self,
        id: &str,
        title: &str,
        subtitle: &str,
        indices: Vec<usize>,
        accent_rgb: RgbColor,
    ) -> MixCard {
        let mut collage = Vec::new();
        for &i in &indices {
            if let Some(ref p) = self.tracks[i].artwork_path {
                if !collage.contains(p) {
                    collage.push(p.clone());
                    if collage.len() == 4 {
                        break;
                    }
                }
            }
        }
        MixCard {
            id: id.to_string(),
            title: title.to_string(),
            subtitle: format!("{} tracks · {subtitle}", indices.len()),
            track_indices: indices,
            collage_artworks: collage,
            accent_rgb,
        }
    }

    /// Sub-millisecond multi-term search + filter + sort over the entire library.
    pub fn filter_and_sort(
        &self,
        query: &str,
        quality_filter: QualityFilter,
        sort: SortOrder,
        subset: Option<&[usize]>,
    ) -> Vec<usize> {
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|s| s.to_ascii_lowercase())
            .collect();

        let iter_indices: Box<dyn Iterator<Item = usize> + '_> = match subset {
            Some(slice) => Box::new(slice.iter().copied()),
            None => Box::new(0..self.tracks.len()),
        };

        let mut out: Vec<usize> = iter_indices
            .filter(|&i| {
                let Some(t) = self.tracks.get(i) else {
                    return false;
                };
                let passes_quality = match quality_filter {
                    QualityFilter::All => true,
                    QualityFilter::HiRes => {
                        matches!(t.quality_tier, QualityTier::HiRes | QualityTier::Atmos)
                    }
                    QualityFilter::Lossless => t.quality_tier == QualityTier::Lossless,
                    QualityFilter::High => t.quality_tier == QualityTier::High,
                    QualityFilter::Low => t.quality_tier == QualityTier::Low,
                    QualityFilter::Suspect => t.quality_tier == QualityTier::Suspect,
                    QualityFilter::Liked => t.liked,
                };
                if !passes_quality {
                    return false;
                }
                if tokens.is_empty() {
                    return true;
                }
                let hay = &self.search_haystacks[i];
                tokens.iter().all(|tok| hay.contains(tok.as_str()))
            })
            .collect();

        match sort {
            SortOrder::RecentlyAdded => {
                out.sort_by(|&a, &b| self.tracks[b].added_at.cmp(&self.tracks[a].added_at))
            }
            SortOrder::Title => out.sort_by(|&a, &b| {
                self.tracks[a]
                    .title
                    .to_ascii_lowercase()
                    .cmp(&self.tracks[b].title.to_ascii_lowercase())
            }),
            SortOrder::Artist => out.sort_by(|&a, &b| {
                self.tracks[a]
                    .artist
                    .to_ascii_lowercase()
                    .cmp(&self.tracks[b].artist.to_ascii_lowercase())
                    .then_with(|| {
                        self.tracks[a]
                            .album
                            .to_ascii_lowercase()
                            .cmp(&self.tracks[b].album.to_ascii_lowercase())
                    })
            }),
            SortOrder::Album => out.sort_by(|&a, &b| {
                self.tracks[a]
                    .album
                    .to_ascii_lowercase()
                    .cmp(&self.tracks[b].album.to_ascii_lowercase())
                    .then_with(|| {
                        self.tracks[a]
                            .track_num
                            .unwrap_or(9999)
                            .cmp(&self.tracks[b].track_num.unwrap_or(9999))
                    })
            }),
            SortOrder::Quality => out.sort_by(|&a, &b| {
                self.tracks[b]
                    .quality_tier
                    .rank()
                    .cmp(&self.tracks[a].quality_tier.rank())
                    .then_with(|| {
                        self.tracks[b]
                            .bitrate_kbps
                            .unwrap_or(0)
                            .cmp(&self.tracks[a].bitrate_kbps.unwrap_or(0))
                    })
            }),
            SortOrder::MostPlayed => out.sort_by(|&a, &b| {
                self.tracks[b]
                    .play_count
                    .cmp(&self.tracks[a].play_count)
                    .then_with(|| self.tracks[b].added_at.cmp(&self.tracks[a].added_at))
            }),
            SortOrder::Duration => out.sort_by(|&a, &b| {
                self.tracks[b]
                    .duration_secs
                    .total_cmp(&self.tracks[a].duration_secs)
            }),
        }

        out
    }
}
