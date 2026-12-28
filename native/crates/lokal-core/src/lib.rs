pub mod artist_split;
pub mod artwork;
pub mod audio;
pub mod autoeq;
pub mod backup;
pub mod cast;
pub mod catalogue;
pub mod cover_flow;
pub mod db;
pub mod discord;
pub mod discovery;
pub mod dsp;
pub mod flow;
pub mod genre_taxonomy;
pub mod greeting;
pub mod kouzu;
pub mod library;
pub mod link_v2;
pub mod lyrics;
pub mod lyrics_physics;
pub mod media_keys;
pub mod model;
pub mod monochrome;
pub mod morneye;
pub mod morneye_crypto;
pub mod motion_art;
pub mod music_video;
pub mod online;
pub mod playlists;
pub mod provider_playlists;
pub mod queue;
pub mod radio;
pub mod recap;
pub mod releases;
pub mod remote_server;
pub mod scanner;
pub mod scrobble;
pub mod settings;
pub mod soulseek;
pub mod spectral;
pub mod tagger;
pub mod telemetry;
pub mod watcher;
pub mod waveform;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::{EQ_FREQUENCIES, EqPreset, SpectrumAnalyzer, TenBandEq};
    use crate::library::{LibraryIndex, QualityFilter, SortOrder};
    use crate::lyrics::{active_line_index, parse_lyrics};
    use crate::model::{QualityTier, RepeatMode, Track, format_duration};
    use crate::playlists::{SmartPlaylistKind, export_m3u8, import_m3u_matching};
    use crate::queue::PlayQueue;
    use crate::recap::{RecapPeriod, build_recap};
    use crate::settings::AppSettings;

    fn sample_track(id: &str, title: &str, artist: &str, album: &str, sr: u32, bd: u32) -> Track {
        let quality_tier = Track::classify_quality(
            Some("FLAC"),
            true,
            Some(sr),
            Some(bd),
            Some(2400),
            false,
            None,
        );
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
            genre: Some("Synthwave; Electronic".into()),
            genres: vec!["Synthwave".into(), "Electronic".into()],
            duration_secs: 320.0,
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
            added_at: chrono::Utc::now().timestamp(),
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
    fn lrc_enhanced_lrc_and_ttml_word_span_parsing() {
        let elrc = "[ti:Afterglow]\n[00:12.50]<00:12.50>Hold <00:13.00>on, <00:13.60>the highway\n[00:18.00]v1: Afterglow";
        let doc = parse_lyrics(elrc, "Test").expect("should parse elrc");
        assert!(doc.synced);
        assert!(doc.word_synced);
        assert_eq!(doc.lines.len(), 2);
        assert_eq!(doc.lines[0].words.len(), 3);
        assert_eq!(doc.lines[1].text, "Afterglow");
        assert_eq!(active_line_index(&doc, 12.6), Some(0));
        assert_eq!(active_line_index(&doc, 18.2), Some(1));

        let ttml = r#"<tt><body><div><p begin="00:05.20"><span begin="00:05.20" end="00:05.80">First</span> <span begin="00:05.90" end="00:06.50">line</span></p><p begin="00:10.00" ttm:role="x-bg">Echo</p></div></body></tt>"#;
        let tdoc = parse_lyrics(ttml, "TTML").expect("should parse ttml");
        assert!(tdoc.synced);
        assert!(tdoc.word_synced);
        assert_eq!(tdoc.lines.len(), 2);
        assert_eq!(tdoc.lines[0].words.len(), 2);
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
    fn sqlite_roundtrip_playlists_history_and_settings() {
        let mut db = db::LokalDb::open_in_memory().expect("open mem db");
        let t1 = sample_track("t1", "Afterglow Drive", "Neon Harbor", "Afterglow", 96000, 24);
        let t2 = sample_track("t2", "Signal Lost", "Neon Harbor", "Signal Lost", 44100, 16);
        db.upsert_scanned_tracks(&[(t1, 100), (t2, 101)]).unwrap();
        db.set_liked("t1", true).unwrap();
        db.increment_play_count("t1").unwrap();
        db.record_play_history("t1", 210).unwrap();
        db.save_spectral_result("t1", "ok", None).unwrap();

        let pl = db.create_playlist("Night Drive").unwrap();
        db.add_track_to_playlist(&pl.id, "t1").unwrap();

        let mut settings = AppSettings::default();
        settings.theme = "midnight".into();
        settings.playback_speed = 1.25;
        settings.save(&db);
        let reloaded = AppSettings::load(&db);
        assert_eq!(reloaded.theme, "midnight");
        assert!((reloaded.playback_speed - 1.25).abs() < 0.01);

        let loaded = db.load_tracks().unwrap();
        assert_eq!(loaded.len(), 2);
        let idx = LibraryIndex::from_tracks(loaded);
        // Electron `genreList.js` groups "Synthwave" into canonical "Electronic".
        assert!(idx.genres.iter().any(|g| g.name == "Electronic"));
        assert!(!idx.genres.iter().any(|g| g.name == "Synthwave"));

        let history = db.load_play_history().unwrap();
        let recap = build_recap(&history, &idx, RecapPeriod::Week);
        assert_eq!(recap.total_plays, 1);
        assert_eq!(recap.top_tracks[0].name, "Afterglow Drive");
    }

    #[test]
    fn smart_playlists_and_m3u8_roundtrip() {
        let t1 = sample_track("t1", "Afterglow Drive", "Neon Harbor", "Afterglow", 96000, 24);
        let mut t2 = sample_track("t2", "Quiet Echo", "Analog Kids", "Cassettes", 44100, 16);
        t2.play_count = 0;
        t2.duration_secs = 180.0;
        let idx = LibraryIndex::from_tracks(vec![t1, t2]);

        assert_eq!(SmartPlaylistKind::TopPlayed.evaluate(&idx), vec![0]);
        assert_eq!(SmartPlaylistKind::UnheardGems.evaluate(&idx), vec![1]);
        assert_eq!(SmartPlaylistKind::LongTracks.evaluate(&idx), vec![0]);
        assert_eq!(SmartPlaylistKind::HiResAndLossless.evaluate(&idx).len(), 2);

        let tmp = std::env::temp_dir().join(format!("lokal-m3u-{}.m3u8", uuid::Uuid::new_v4()));
        let refs: Vec<&Track> = idx.tracks.iter().collect();
        let written = export_m3u8(&tmp, "Synth Mix", &refs).unwrap();
        assert_eq!(written, 2);
        let (name, matched) = import_m3u_matching(&tmp, &idx).unwrap();
        assert_eq!(name, "Synth Mix");
        assert_eq!(matched, vec!["t1".to_string(), "t2".to_string()]);
        let _ = std::fs::remove_file(&tmp);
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
    fn scanner_spectral_and_simd_artwork_pipeline() {
        let tmp = std::env::temp_dir().join(format!("lokal-scan-test-{}", uuid::Uuid::new_v4()));
        let music_dir = tmp.join("music");
        let art_dir = tmp.join("art");
        std::fs::create_dir_all(&music_dir).unwrap();
        std::fs::create_dir_all(&art_dir).unwrap();

        // Synthesize a 48kHz 16-bit stereo WAV with full-band content (440 Hz + 20.5 kHz harmonic)
        let wav_path = music_dir.join("test_tone.wav");
        let sr: u32 = 48_000;
        let frames: u32 = 16_384;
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
        for i in 0..frames {
            let t = i as f32 / sr as f32;
            let mut s = (2.0 * std::f32::consts::PI * 2000.0 * t).sin() * 0.35;
            for f_hz in [15500.0, 16500.0, 17500.0, 18500.0, 19500.0, 20500.0] {
                s += (2.0 * std::f32::consts::PI * f_hz * t).sin() * 0.08;
            }
            let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
            wav.extend_from_slice(&v.to_le_bytes());
            wav.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(&wav_path, &wav).unwrap();

        let cover_path = music_dir.join("cover.png");
        let img_buf = image::RgbImage::from_fn(256, 256, |x, y| {
            image::Rgb([(x % 255) as u8, 60, (y % 255) as u8])
        });
        image::DynamicImage::ImageRgb8(img_buf)
            .save(&cover_path)
            .unwrap();

        let res =
            scanner::scan_folders(&[music_dir], &art_dir, &std::collections::HashMap::new(), None)
                .expect("scan should succeed");
        assert_eq!(res.scanned.len(), 1);
        let (track, _) = &res.scanned[0];
        assert_eq!(track.sample_rate, Some(48_000));
        assert!(track.lossless);
        assert!(track.artwork_path.is_some());

        // Run pure-Rust spectral fake-FLAC check: full-band WAV -> "ok"
        let spec = spectral::analyze_file_spectrum(&wav_path).expect("spectral check ok");
        assert_eq!(spec.verdict, "ok");

        // Also test a band-limited WAV (only 2kHz) -> "lossy"
        let fake_wav_path = tmp.join("fake_flac.wav");
        let mut fake = wav[..44].to_vec();
        for i in 0..frames {
            let t = i as f32 / sr as f32;
            let s = (2.0 * std::f32::consts::PI * 2000.0 * t).sin() * 0.5;
            let v = (s * 32767.0) as i16;
            fake.extend_from_slice(&v.to_le_bytes());
            fake.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(&fake_wav_path, &fake).unwrap();
        let fake_spec = spectral::analyze_file_spectrum(&fake_wav_path).expect("fake check ok");
        assert_eq!(fake_spec.verdict, "lossy");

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

    #[test]
    fn remote_server_http_roundtrip_and_upnp_parser() {
        let mut srv = remote_server::RemoteServer::start(0).expect("start ephemeral remote server");
        srv.update_state(remote_server::RemoteStateSnapshot {
            playing: true,
            title: "Afterglow Drive".into(),
            artist: "Neon Harbor".into(),
            album: "Afterglow".into(),
            quality: "HI-RES".into(),
            duration_secs: 210.0,
            volume: 0.9,
            ..Default::default()
        });

        let port = srv.port();
        let state_url = format!("http://127.0.0.1:{port}/api/state");
        let cmd_url = format!("http://127.0.0.1:{port}/api/command");

        let mut resp = ureq::get(&state_url).call().expect("GET /api/state ok");
        let body: serde_json::Value = resp.body_mut().read_json().expect("valid JSON");
        assert_eq!(body["title"], "Afterglow Drive");
        assert_eq!(body["playing"], true);

        let _ = ureq::post(&cmd_url)
            .send_json(serde_json::json!({"cmd": "next"}))
            .expect("POST /api/command ok");
        std::thread::sleep(std::time::Duration::from_millis(60));
        let cmds = srv.poll_commands();
        assert_eq!(cmds.len(), 1);
        assert!(matches!(cmds[0], remote_server::RemoteCommand::Next));
        srv.stop();

        let sample_xml = r#"<root><device><friendlyName>Living Room WiiM</friendlyName><serviceList><service><serviceType>urn:schemas-upnp-org:service:AVTransport:1</serviceType><controlURL>/upnp/control/rendertransport1</controlURL></service></serviceList></device></root>"#;
        let dev = cast::parse_upnp_device("http://192.168.1.42:49152/desc.xml", sample_xml)
            .expect("should parse UPnP renderer");
        assert_eq!(dev.name, "Living Room WiiM");
        assert_eq!(dev.control_url, "http://192.168.1.42:49152/upnp/control/rendertransport1");
    }

    #[test]
    fn lokal_link_v2_endpoints_pin_and_handoff() {
        let cfg = remote_server::RemoteConfig {
            device_id: "test-desk-1".into(),
            device_name: "Studio Mac".into(),
            version: "1.1.0".into(),
            require_pin: true,
            pin: "482910".into(),
            db_path: None,
            active_user_id: "guest".into(),
        };
        let mut srv =
            remote_server::RemoteServer::start_with_config(0, cfg).expect("start link v2 server");
        srv.update_state(remote_server::RemoteStateSnapshot {
            playing: true,
            title: "Midnight Signal".into(),
            artist: "Neon Harbor".into(),
            album: "Afterglow".into(),
            quality: "HI-RES".into(),
            position_secs: 42.5,
            duration_secs: 210.0,
            volume: 1.25,
            playback_speed: 1.0,
            liked: true,
            eq_enabled: true,
            output_device: "USB DAC".into(),
            track_id: Some("trk-1".into()),
            queue_len: 2,
            ..Default::default()
        });
        srv.update_queue(remote_server::RemoteQueueSnapshot {
            current_index: Some(0),
            items: vec![
                remote_server::RemoteQueueItem {
                    queue_index: 0,
                    track_id: "trk-1".into(),
                    title: "Midnight Signal".into(),
                    artist: "Neon Harbor".into(),
                    album: "Afterglow".into(),
                    duration_secs: 210.0,
                    quality: "HI-RES".into(),
                    is_current: true,
                },
                remote_server::RemoteQueueItem {
                    queue_index: 1,
                    track_id: "trk-2".into(),
                    title: "Chrome Rain".into(),
                    artist: "Neon Harbor".into(),
                    album: "Afterglow".into(),
                    duration_secs: 185.0,
                    quality: "LOSSLESS".into(),
                    is_current: false,
                },
            ],
        });
        srv.update_lyrics(remote_server::RemoteLyricsSnapshot {
            track_id: Some("trk-1".into()),
            synced: true,
            lines: vec![
                remote_server::RemoteLyricLine {
                    time_ms: Some(12000),
                    text: "Hold on to the highway".into(),
                },
            ],
        });
        srv.update_devices_state(
            vec![remote_server::RemoteOutputInfo {
                name: "USB DAC".into(),
                is_default: true,
                is_active: true,
            }],
            vec![],
        );

        let port = srv.port();
        let base = format!("http://127.0.0.1:{port}");

        // /api/info is always public even when PIN is enabled
        let info: serde_json::Value = ureq::get(&format!("{base}/api/info"))
            .call()
            .expect("GET /api/info ok")
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(info["proto"], "lokal-link-v2");
        assert_eq!(info["name"], "Studio Mac");
        assert_eq!(info["pin_required"], true);

        // Protected endpoint without PIN returns 401
        let unauth = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .new_agent()
            .get(&format!("{base}/api/state"))
            .call()
            .expect("GET /api/state without pin");
        assert_eq!(unauth.status().as_u16(), 401);

        // Register a connected device with PIN header
        let reg: serde_json::Value = ureq::post(&format!("{base}/api/devices/register"))
            .header("X-Lokal-Pin", "482910")
            .send_json(serde_json::json!({
                "device_id": "pixel-9",
                "name": "Pixel 9 Pro",
                "platform": "android"
            }))
            .expect("POST /api/devices/register ok")
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(reg["ok"], true);
        assert_eq!(reg["connected_count"], 1);

        // /api/devices returns registered device + audio outputs
        let devs: serde_json::Value = ureq::get(&format!("{base}/api/devices?pin=482910"))
            .call()
            .expect("GET /api/devices ok")
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(devs["device_name"], "Studio Mac");
        assert_eq!(devs["connected_devices"].as_array().unwrap().len(), 1);
        assert_eq!(devs["audio_outputs"][0]["name"], "USB DAC");

        // /api/queue and /api/lyrics
        let q: serde_json::Value = ureq::get(&format!("{base}/api/queue"))
            .header("X-Lokal-Pin", "482910")
            .call()
            .expect("GET /api/queue ok")
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(q["current_index"], 0);
        assert_eq!(q["items"].as_array().unwrap().len(), 2);

        let lyr: serde_json::Value = ureq::get(&format!("{base}/api/lyrics"))
            .header("X-Lokal-Pin", "482910")
            .call()
            .expect("GET /api/lyrics ok")
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(lyr["synced"], true);
        assert_eq!(lyr["lines"][0]["time_ms"], 12000);

        // /api/handoff/pull returns full handoff snapshot and queues HandoffPull pause command
        let pull: serde_json::Value = ureq::post(&format!("{base}/api/handoff/pull"))
            .header("X-Lokal-Pin", "482910")
            .send_empty()
            .expect("POST /api/handoff/pull ok")
            .body_mut()
            .read_json()
            .unwrap();
        assert_eq!(pull["track_id"], "trk-1");
        assert_eq!(pull["position_ms"], 42500);
        assert_eq!(pull["was_playing"], true);
        assert_eq!(pull["queue"].as_array().unwrap().len(), 2);

        // /api/handoff/push sends HandoffPush back to desktop
        let _ = ureq::post(&format!("{base}/api/handoff/push"))
            .header("X-Lokal-Pin", "482910")
            .send_json(serde_json::json!({
                "track_id": "trk-1",
                "position_ms": 61200,
                "play": true
            }))
            .expect("POST /api/handoff/push ok");

        std::thread::sleep(std::time::Duration::from_millis(60));
        let cmds = srv.poll_commands();
        assert!(cmds.iter().any(|c| matches!(c, remote_server::RemoteCommand::HandoffPull)));
        assert!(cmds.iter().any(|c| matches!(
            c,
            remote_server::RemoteCommand::HandoffPush { position_ms: 61200, play: true, .. }
        )));
        srv.stop();
    }

    #[test]
    fn lokal_link_v2_electron_mobile_http_protocol() {
        use std::io::{Read, Write};
        use std::net::TcpStream;

        let http = |port: u16, req: &str| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
            s.write_all(req.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };

        let cfg = remote_server::RemoteConfig {
            device_id: "ignore-me".into(),
            device_name: "Lokal Test PC".into(),
            version: "2.0.1".into(),
            require_pin: true,
            pin: "123456".into(),
            db_path: None,
            active_user_id: "user-1".into(),
        };
        let mut srv = remote_server::RemoteServer::start_with_config(0, cfg).unwrap();
        let port = srv.port();
        srv.update_state(remote_server::RemoteStateSnapshot {
            playing: true,
            title: "Starlight".into(),
            artist: "Muse".into(),
            album: "BHAR".into(),
            position_secs: 15.0,
            duration_secs: 240.0,
            volume: 0.75,
            shuffle: true,
            repeat: "all".into(),
            track_id: Some("t-42".into()),
            ..Default::default()
        });

        let pairing = srv.create_pairing();
        assert_eq!(pairing.code.len(), 6);
        let pair_body = serde_json::json!({
            "code": pairing.code,
            "deviceId": "mobile-dev-1234",
            "deviceName": "iPhone Test"
        })
        .to_string();
        let pair_resp = http(
            port,
            &format!(
                "POST /api/remote/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                pair_body.len(),
                pair_body
            ),
        );
        assert!(pair_resp.starts_with("HTTP/1.1 200 OK"), "pair_resp={pair_resp}");
        let pair_json: serde_json::Value =
            serde_json::from_str(pair_resp.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        let token = pair_json["token"].as_str().unwrap();

        let state_resp = http(
            port,
            &format!("GET /api/remote/state HTTP/1.1\r\nHost: 127.0.0.1\r\nx-remote-token: {token}\r\nConnection: close\r\n\r\n"),
        );
        assert!(state_resp.starts_with("HTTP/1.1 200 OK"));
        let st: serde_json::Value =
            serde_json::from_str(state_resp.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(st["connected"], true);
        assert_eq!(st["isPlaying"], true);
        assert_eq!(st["repeat"], "all");
        assert_eq!(st["shuffle"], true);
        assert_eq!(st["currentTrack"]["title"], "Starlight");

        let cmd_body = r#"{"action":"setRepeat","value":"one"}"#;
        let cmd_resp = http(
            port,
            &format!(
                "POST /api/remote/command HTTP/1.1\r\nHost: 127.0.0.1\r\nx-remote-token: {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                cmd_body.len(),
                cmd_body
            ),
        );
        assert!(cmd_resp.starts_with("HTTP/1.1 200 OK"));
        let cmds = srv.poll_commands();
        assert!(matches!(cmds.first(), Some(remote_server::RemoteCommand::SetRepeat { mode }) if mode == "one"));

        srv.stop();
    }

    #[test]
    fn volume_booster_soft_limiter_and_queue_moves() {
        // Transparent below knee (0.85)
        assert!((dsp::soft_limit_sample(0.0)).abs() < 1e-6);
        assert!((dsp::soft_limit_sample(0.5) - 0.5).abs() < 1e-6);
        assert!((dsp::soft_limit_sample(-0.85) + 0.85).abs() < 1e-6);
        // Smoothly bounded strictly inside (-1.0, 1.0) at 150% boost and beyond
        let boosted_pos = dsp::soft_limit_sample(1.5);
        let boosted_neg = dsp::soft_limit_sample(-2.2);
        assert!(boosted_pos > 0.85 && boosted_pos < 1.0);
        assert!(boosted_neg < -0.85 && boosted_neg > -1.0);

        // Queue push_back, move_upcoming, remove_at
        let mut q = PlayQueue::new();
        q.set_queue(vec![10, 20, 30], 0);
        q.push_back(40);
        assert_eq!(q.upcoming(), vec![20, 30, 40]);
        assert!(q.move_upcoming(2, 0));
        assert_eq!(q.upcoming(), vec![40, 20, 30]);
        assert!(q.remove_at(2)); // removes 20
        assert_eq!(q.upcoming(), vec![40, 30]);
    }

    #[test]
    fn smart_shuffle_180_track_uniformity_and_repeat_reshuffle() {
        let tracks: Vec<Track> = (0..180)
            .map(|i| {
                sample_track(
                    &format!("trk-{i}"),
                    &format!("Track {i}"),
                    &format!("Artist {}", i % 18),
                    &format!("Album {}", i % 30),
                    44100,
                    16,
                )
            })
            .collect();
        let all_indices: Vec<usize> = (0..tracks.len()).collect();
        // Simulate a user who has heard all 180 tracks (exact worst-case for fixed 100/20 buckets)
        let mut persisted_recent: Vec<String> = (0..180).map(|i| format!("trk-{i}")).collect();
        let mut q = PlayQueue::new();
        let mut seen = std::collections::HashSet::new();
        let mut first_tracks = std::collections::HashSet::new();
        let mut same_artist_adjacent = 0usize;
        let mut total_pairs = 0usize;

        for _session in 0..35 {
            let ctx = queue::ShuffleContext {
                tracks: &tracks,
                persisted_recent_ids: &persisted_recent,
            };
            let first = q.set_queue_shuffled(all_indices.clone(), Some(&ctx)).unwrap();
            first_tracks.insert(first);
            let active = q.active_items().to_vec();
            assert_eq!(active.len(), 180);
            for step in 0..12 {
                let ti = active[step];
                seen.insert(ti);
                q.record_visit(ti);
                let tid = tracks[ti].id.clone();
                persisted_recent.retain(|x| x != &tid);
                persisted_recent.insert(0, tid);
                if step > 0 {
                    total_pairs += 1;
                    if tracks[active[step]].artist == tracks[active[step - 1]].artist {
                        same_artist_adjacent += 1;
                    }
                }
            }
        }

        // Unpinned Shuffle All must NOT pin track 0 every time
        assert!(first_tracks.len() >= 15, "Shuffle All first track lacked diversity: {}", first_tracks.len());
        // Must cover broad range of the 180-song library instead of cycling a stuck subset
        assert!(seen.len() >= 145, "Expected >=145/180 unique tracks across 35 sessions, got {}", seen.len());
        // Artist de-clumping keeps adjacent same-artist rate very low
        assert!((same_artist_adjacent as f64) / (total_pairs as f64) < 0.05);

        // Repeat All automatically reshuffles at the end of a cycle and avoids immediate repeat
        q.repeat = RepeatMode::All;
        let ctx = queue::ShuffleContext {
            tracks: &tracks,
            persisted_recent_ids: &persisted_recent,
        };
        q.set_queue_shuffled(all_indices.clone(), Some(&ctx));
        let first_pass = q.active_items().to_vec();
        let last_track = *first_pass.last().unwrap();
        q.jump_to_index(first_pass.len() - 1);
        let wrapped = q.next_with_context(false, Some(&ctx)).unwrap();
        assert_ne!(wrapped, last_track, "Repeat All must not immediately repeat the last track");
        assert_ne!(q.active_items(), first_pass.as_slice(), "Repeat All must reshuffle on cycle wrap");
    }
}

