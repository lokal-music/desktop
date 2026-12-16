pub mod artwork;
pub mod audio;
pub mod db;
pub mod dsp;
pub mod library;
pub mod lyrics;
pub mod media_keys;
pub mod model;
pub mod queue;
pub mod scanner;
pub mod telemetry;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::{EQ_FREQUENCIES, EqPreset, SpectrumAnalyzer, TenBandEq};
    use crate::library::{LibraryIndex, QualityFilter, SortOrder};
    use crate::lyrics::{active_line_index, parse_lyrics};
    use crate::model::{QualityTier, RepeatMode, Track, format_duration};
    use crate::queue::PlayQueue;

    fn sample_track(id: &str, title: &str, artist: &str, album: &str, sr: u32, bd: u32) -> Track {
        let quality_tier = Track::classify_quality(Some("FLAC"), true, Some(sr), Some(bd), Some(2400), false, None);
        Track {
            id: id.into(),
            file_path: format!("/music/{id}.flac"),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            album_artist: None,
            track_num: Some(1),
            disc_num: Some(1),
            year: Some(2025),
            genre: Some("Synthwave".into()),
            duration_secs: 214.0,
            artwork_path: None,
            bitrate_kbps: Some(2400),
            sample_rate: Some(sr),
            bit_depth: Some(bd),
            codec: Some("FLAC".into()),
            lossless: true,
            atmos_verified: false,
            spectral_verdict: None,
            play_count: 10,
            liked: false,
            added_at: 1_700_000_000,
            quality_tier,
        }
    }

    #[test]
    fn quality_classification_matches_lokal_tiers() {
        assert_eq!(
            Track::classify_quality(Some("FLAC"), true, Some(96000), Some(24), Some(3100), false, None),
            QualityTier::HiRes
        );
        assert_eq!(
            Track::classify_quality(Some("FLAC"), true, Some(44100), Some(16), Some(950), false, None),
            QualityTier::Lossless
        );
        assert_eq!(
            Track::classify_quality(Some("FLAC"), true, Some(44100), Some(16), Some(950), false, Some("suspect")),
            QualityTier::Suspect
        );
        assert_eq!(
            Track::classify_quality(Some("Opus"), false, Some(48000), None, Some(160), false, None),
            QualityTier::High
        );
        assert_eq!(
            Track::classify_quality(Some("MP3"), false, Some(44100), None, Some(128), false, None),
            QualityTier::Low
        );
        assert_eq!(
            Track::classify_quality(Some("E-AC-3"), false, Some(48000), None, Some(768), true, None),
            QualityTier::Atmos
        );
    }

    #[test]
    fn lrc_enhanced_lrc_and_ttml_parsing() {
        let elrc = "[ti:Afterglow]\n[00:12.50]<00:12.50>Hold <00:13.00>on, <00:13.60>the highway\n[00:18.00]v1: Afterglow";
        let doc = parse_lyrics(elrc, "Test").expect("should parse elrc");
        assert!(doc.synced);
        assert!(doc.word_synced);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].words.len(), 3);
        assert_eq!(doc.lines[1].text, "Afterglow");
        assert_eq!(active_line_index(&doc, 12.6), Some(0));
        assert_eq!(active_line_index(&doc, 18.2), Some(1));

        let ttml = r#"<tt><body><div><p begin="00:05.20">First line</p><p begin="00:10.00" ttm:role="x-bg">Echo</p></div></body></tt>"#;
        let tdoc = parse_lyrics(ttml, "TTML").expect("should parse ttml");
        assert!(tdoc.synced);
        assert_eq!(tdoc.lines.len(), 2);
        assert!(!tdoc.lines[0].is_background);
        assert!(tdoc.lines[1].is_background);
    }

    #[test]
    fn dsp_eq_bypass_and_spectrum_analyzer() {
        assert_eq!(EQ_FREQUENCIES.len(), 10);
        let mut eq = TenBandEq::new(48_000);
        assert!(!eq.is_active());
        assert_eq!(eq.process_stereo(0.5, -0.5), (0.5, -0.5));

        eq.configure(true, EqPreset::BassBoost.gains_db());
        assert!(eq.is_active());
        let (l, r) = eq.process_stereo(0.25, -0.25);
        assert!(l.is_finite() && r.is_finite());

        let mut fft = SpectrumAnalyzer::new();
        for i in 0..1024 {
            let s = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48000.0).sin();
            fft.push_mono(s);
        }
        let bands = fft.compute_bands();
        assert!(bands.iter().any(|&v| v > 0.1));
    }

    #[test]
    fn sqlite_roundtrip_and_playlists() {
        let mut db = db::LokalDb::open_in_memory().expect("open mem db");
        let t1 = sample_track("t1", "Afterglow Drive", "Neon Harbor", "Afterglow", 96000, 24);
        let t2 = sample_track("t2", "Signal Lost", "Neon Harbor", "Signal Lost", 44100, 16);
        db.upsert_scanned_tracks(&[(t1, 100), (t2, 101)]).unwrap();
        db.set_liked("t1", true).unwrap();
        db.increment_play_count("t1").unwrap();

        let pl = db.create_playlist("Night Drive").unwrap();
        db.add_track_to_playlist(&pl.id, "t1").unwrap();

        let loaded = db.load_tracks().unwrap();
        assert_eq!(loaded.len(), 2);
        let loaded_t1 = loaded.iter().find(|t| t.id == "t1").unwrap();
        assert!(loaded_t1.liked);
        assert_eq!(loaded_t1.quality_tier, QualityTier::HiRes);

        let playlists = db.load_playlists().unwrap();
        assert_eq!(playlists.len(), 1);
        assert_eq!(playlists[0].track_ids, vec!["t1".to_string()]);
    }

    #[test]
    fn queue_shuffle_repeat_and_search() {
        let mut q = PlayQueue::new();
        assert_eq!(q.set_queue(vec![0, 1, 2], 0), Some(0));
        assert_eq!(q.next(false), Some(1));
        assert_eq!(q.next(false), Some(2));
        assert_eq!(q.next(false), None);
        q.repeat = RepeatMode::All;
        assert_eq!(q.next(false), Some(0));
        q.repeat = RepeatMode::One;
        assert_eq!(q.next(false), Some(0));
        assert!(q.toggle_shuffle());
        assert_eq!(q.current_track_index(), Some(0));

        let idx = LibraryIndex::from_tracks(vec![
            sample_track("1", "Afterglow Drive", "Neon Harbor", "Afterglow", 96000, 24),
            sample_track("2", "Tape Hiss Love", "Analog Kids", "Cassettes", 44100, 16),
        ]);
        let hits = idx.filter_and_sort("neon after", QualityFilter::HiRes, SortOrder::Title, None);
        assert_eq!(hits, vec![0]);
        assert_eq!(format_duration(214.0), "3:34");
    }

    #[test]
    fn scanner_wav_and_simd_artwork_pipeline() {
        let tmp = std::env::temp_dir().join(format!("lokal-scan-test-{}", uuid::Uuid::new_v4()));
        let music_dir = tmp.join("music");
        let art_dir = tmp.join("art");
        std::fs::create_dir_all(&music_dir).unwrap();
        std::fs::create_dir_all(&art_dir).unwrap();

        // Write a tiny valid 48kHz 16-bit stereo WAV file
        let wav_path = music_dir.join("test_tone.wav");
        let sr: u32 = 48_000;
        let frames: u32 = 4800;
        let data_bytes = frames * 4;
        let mut wav = Vec::with_capacity((44 + data_bytes) as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&sr.to_le_bytes());
        wav.extend_from_slice(&(sr * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        wav.resize((44 + data_bytes) as usize, 0);
        std::fs::write(&wav_path, &wav).unwrap();

        // Write a cover.png next to the WAV and test SIMD resize + dominant color extraction
        let cover_path = music_dir.join("cover.png");
        let img_buf = image::RgbImage::from_fn(256, 256, |x, y| {
            image::Rgb([(x % 255) as u8, 60, (y % 255) as u8])
        });
        image::DynamicImage::ImageRgb8(img_buf)
            .save(&cover_path)
            .unwrap();

        let res = scanner::scan_folders(&[music_dir], &art_dir, &std::collections::HashMap::new(), None)
            .expect("scan should succeed");
        assert_eq!(res.scanned.len(), 1);
        let (track, _) = &res.scanned[0];
        assert_eq!(track.sample_rate, Some(48_000));
        assert!(track.lossless);
        assert!(track.artwork_path.is_some());

        let pipe = artwork::ArtworkPipeline::new(tmp.join("thumbs"));
        let thumb = pipe
            .thumbnail_path(cover_path.to_str().unwrap(), 96)
            .expect("thumbnail should generate");
        assert!(thumb.exists());
        let dom = pipe.dominant_color(cover_path.to_str().unwrap());
        assert!(dom.r > 0 || dom.g > 0 || dom.b > 0);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn large_library_50k_search_speed() {
        let mut tracks = Vec::with_capacity(50_000);
        for i in 0..50_000 {
            let mut t = sample_track(
                &format!("id-{i}"),
                &format!("Track Number {i}"),
                &format!("Artist {}", i % 500),
                &format!("Album {}", i % 2000),
                if i % 3 == 0 { 96000 } else { 44100 },
                if i % 3 == 0 { 24 } else { 16 },
            );
            if i == 42_123 {
                t.title = "Afterglow Midnight Neon".into();
            }
            tracks.push(t);
        }
        let idx = LibraryIndex::from_tracks(tracks);
        let t0 = std::time::Instant::now();
        let hits = idx.filter_and_sort("afterglow neon", QualityFilter::All, SortOrder::Title, None);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(hits, vec![42_123]);
        assert!(ms < 250.0, "50k search should stay fast, took {ms:.2} ms");
    }
}
