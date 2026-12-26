use crate::model::{PlaybackStatus, Track};
use souvlaki::{MediaControls, MediaMetadata, MediaPlayback, MediaPosition};
#[cfg(not(target_os = "windows"))]
use souvlaki::{MediaControlEvent, PlatformConfig};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub enum MediaCommand {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
    SeekTo(f64),
}

pub struct OsMediaControls {
    controls: Option<MediaControls>,
    rx: Receiver<MediaCommand>,
}

impl OsMediaControls {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();

        // On Windows, souvlaki requires a valid HWND; skip if unavailable so we never panic.
        #[cfg(target_os = "windows")]
        let controls: Option<MediaControls> = None;

        #[cfg(not(target_os = "windows"))]
        let controls: Option<MediaControls> = {
            let config = PlatformConfig {
                dbus_name: "com.lokal.music.native",
                display_name: "Lokal",
                hwnd: None,
            };
            match MediaControls::new(config) {
                Ok(mut mc) => {
                    let tx_clone = tx.clone();
                    if mc
                        .attach(move |event| {
                            let cmd = match event {
                                MediaControlEvent::Play => Some(MediaCommand::Play),
                                MediaControlEvent::Pause => Some(MediaCommand::Pause),
                                MediaControlEvent::Toggle => Some(MediaCommand::Toggle),
                                MediaControlEvent::Next => Some(MediaCommand::Next),
                                MediaControlEvent::Previous => Some(MediaCommand::Previous),
                                MediaControlEvent::Stop => Some(MediaCommand::Stop),
                                MediaControlEvent::SetPosition(pos) => {
                                    Some(MediaCommand::SeekTo(pos.0.as_secs_f64()))
                                }
                                _ => None,
                            };
                            if let Some(c) = cmd {
                                let _ = tx_clone.send(c);
                            }
                        })
                        .is_ok()
                    {
                        Some(mc)
                    } else {
                        None
                    }
                }
                Err(_) => None,
            }
        };

        let _ = tx;
        Self { controls, rx }
    }

    pub fn poll_commands(&self) -> Vec<MediaCommand> {
        let mut cmds = Vec::new();
        while let Ok(c) = self.rx.try_recv() {
            cmds.push(c);
        }
        cmds
    }

    pub fn update_metadata(&mut self, track: &Track) {
        let Some(ref mut mc) = self.controls else {
            return;
        };
        let cover_url = track.artwork_path.as_ref().map(|p| {
            if p.starts_with("file://") || p.starts_with("http") {
                p.clone()
            } else {
                format!("file://{p}")
            }
        });
        let _ = mc.set_metadata(MediaMetadata {
            title: Some(&track.title),
            album: Some(&track.album),
            artist: Some(&track.artist),
            cover_url: cover_url.as_deref(),
            duration: if track.duration_secs > 0.0 {
                Some(Duration::from_secs_f64(track.duration_secs))
            } else {
                None
            },
        });
    }

    pub fn update_playback(&mut self, status: PlaybackStatus, position_secs: f64) {
        let Some(ref mut mc) = self.controls else {
            return;
        };
        let pos = Some(MediaPosition(Duration::from_secs_f64(position_secs.max(0.0))));
        let state = match status {
            PlaybackStatus::Stopped => MediaPlayback::Stopped,
            PlaybackStatus::Paused => MediaPlayback::Paused { progress: pos },
            PlaybackStatus::Playing => MediaPlayback::Playing { progress: pos },
        };
        let _ = mc.set_playback(state);
    }
}

impl Default for OsMediaControls {
    fn default() -> Self {
        Self::new()
    }
}
