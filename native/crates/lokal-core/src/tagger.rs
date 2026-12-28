use anyhow::{Context, Result};
use lofty::config::WriteOptions;
use lofty::file::{TaggedFileExt, AudioFile};
use lofty::probe::Probe;
use lofty::tag::{Accessor, Tag};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct TagEdit {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: Option<String>,
    pub year: Option<i32>,
    pub track_num: Option<u32>,
}

/// Writes updated metadata tags directly into the audio file via `lofty`.
pub fn write_audio_tags(path: &Path, edit: &TagEdit) -> Result<()> {
    let mut tagged = Probe::open(path)
        .with_context(|| format!("open {}", path.display()))?
        .guess_file_type()?
        .read()?;

    let tag_type = tagged.primary_tag_type();
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }

    if let Some(tag) = tagged.primary_tag_mut() {
        tag.set_title(edit.title.clone());
        tag.set_artist(edit.artist.clone());
        tag.set_album(edit.album.clone());
        if let Some(ref g) = edit.genre {
            if g.trim().is_empty() {
                tag.remove_genre();
            } else {
                tag.set_genre(g.clone());
            }
        }
        if let Some(y) = edit.year {
            if let Ok(year_u16) = u16::try_from(y) {
                tag.set_date(lofty::tag::items::Timestamp {
                    year: year_u16,
                    month: None,
                    day: None,
                    hour: None,
                    minute: None,
                    second: None,
                });
            }
        }
        if let Some(tn) = edit.track_num {
            tag.set_track(tn);
        }
    }

    tagged
        .save_to_path(path, WriteOptions::default())
        .with_context(|| format!("failed to write tags to {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_wav_bytes() -> Vec<u8> {
        let mut wav = Vec::with_capacity(44 + 4);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(40u32).to_le_bytes()); // chunk size = 36 + data_len(4)
        wav.extend_from_slice(b"WAVE");
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&(16u32).to_le_bytes());
        wav.extend_from_slice(&(1u16).to_le_bytes()); // PCM
        wav.extend_from_slice(&(1u16).to_le_bytes()); // mono
        wav.extend_from_slice(&(44100u32).to_le_bytes());
        wav.extend_from_slice(&(88200u32).to_le_bytes());
        wav.extend_from_slice(&(2u16).to_le_bytes());
        wav.extend_from_slice(&(16u16).to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(4u32).to_le_bytes());
        wav.extend_from_slice(&[0u8; 4]);
        wav
    }

    #[test]
    fn write_audio_tags_handles_accented_windows_paths_and_unicode_metadata() {
        let base = std::env::temp_dir().join(format!("lokal_tag_unicode_{}", uuid::Uuid::new_v4()));
        let dir = base.join("Camila Moreno").join("Zapandú");
        std::fs::create_dir_all(&dir).unwrap();
        let wav_path = dir.join("Máquinas Sin Dios (Re-versión).wav");
        std::fs::write(&wav_path, minimal_wav_bytes()).unwrap();

        let edit = TagEdit {
            title: "Máquinas Sin Dios (Re-versión)".to_string(),
            artist: "Camila Moreno".to_string(),
            album: "Zapandú".to_string(),
            genre: Some("Art Pop".to_string()),
            year: Some(2024),
            track_num: Some(1),
        };
        write_audio_tags(&wav_path, &edit).expect("write Unicode tags to accented WAV path");

        let tagged = Probe::open(&wav_path).unwrap().guess_file_type().unwrap().read().unwrap();
        let tag = tagged.primary_tag().expect("primary tag present");
        assert_eq!(tag.title().as_deref(), Some("Máquinas Sin Dios (Re-versión)"));
        assert_eq!(tag.artist().as_deref(), Some("Camila Moreno"));
        assert_eq!(tag.album().as_deref(), Some("Zapandú"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
