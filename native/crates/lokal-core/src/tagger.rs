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
