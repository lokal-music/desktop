use crate::scanner::is_audio_file;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct LibraryWatcher {
    _watcher: Option<RecommendedWatcher>,
    dirty: Arc<AtomicBool>,
    watched: Vec<PathBuf>,
}

impl LibraryWatcher {
    pub fn new() -> Self {
        Self {
            _watcher: None,
            dirty: Arc::new(AtomicBool::new(false)),
            watched: Vec::new(),
        }
    }

    pub fn watch_folders(&mut self, folders: &[PathBuf]) {
        if self.watched == folders {
            return;
        }
        self._watcher = None;
        self.watched = folders.to_vec();
        if folders.is_empty() {
            return;
        }

        let dirty = Arc::clone(&self.dirty);
        let watcher_res = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res {
                let interesting = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                );
                if interesting
                    && event.paths.iter().any(|p| {
                        let in_incoming = p.components().any(|c| {
                            c.as_os_str() == std::ffi::OsStr::new(crate::online::INCOMING_DIR_NAME)
                        });
                        !in_incoming && is_audio_file(p)
                    })
                {
                    dirty.store(true, Ordering::Release);
                }
            }
        });

        if let Ok(mut w) = watcher_res {
            for f in folders {
                if f.exists() {
                    let _ = w.watch(f, RecursiveMode::Recursive);
                }
            }
            self._watcher = Some(w);
        }
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn is_active(&self) -> bool {
        self._watcher.is_some()
    }
}

impl Default for LibraryWatcher {
    fn default() -> Self {
        Self::new()
    }
}
