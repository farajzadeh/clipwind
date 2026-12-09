//! Clipboard history, newest first, saved to disk by a background thread

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

pub struct History {
    pub items: Vec<String>,
    saver: Option<Sender<Option<String>>>,
}

impl History {
    pub fn path() -> PathBuf {
        crate::config::data_dir().join("history.json")
    }

    pub fn load(save: bool) -> History {
        let items = if save {
            std::fs::read_to_string(Self::path())
                .ok()
                .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        History { items, saver: Some(spawn_saver()) }
    }

    /// For tests: never touches the disk
    #[cfg(test)]
    pub fn in_memory(items: Vec<&str>) -> History {
        History { items: items.into_iter().map(String::from).collect(), saver: None }
    }

    pub fn add(&mut self, text: String, dedupe: bool, max: usize) {
        if dedupe {
            self.items.retain(|t| *t != text);
        }
        self.items.insert(0, text);
        self.items.truncate(max);
    }

    pub fn move_to_top(&mut self, index: usize) {
        if index < self.items.len() {
            let t = self.items.remove(index);
            self.items.insert(0, t);
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Indices of items containing every word of `query`, case-insensitive
    pub fn search(&self, query: &str) -> Vec<usize> {
        let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                let t = t.to_lowercase();
                terms.iter().all(|w| t.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// Queue a save (or a delete, if saving is off). Writes are batched.
    pub fn persist(&self, save: bool) {
        if let Some(tx) = &self.saver {
            let _ = tx.send(if save { serde_json::to_string(&self.items).ok() } else { None });
        }
    }
}

/// One thread owns the file: it waits for a quiet moment, then writes the newest state
fn spawn_saver() -> Sender<Option<String>> {
    let (tx, rx) = mpsc::channel::<Option<String>>();
    std::thread::Builder::new()
        .name("history-saver".into())
        .spawn(move || {
            while let Ok(mut latest) = rx.recv() {
                while let Ok(next) = rx.recv_timeout(Duration::from_millis(400)) {
                    latest = next;
                }
                write(latest);
            }
        })
        .expect("spawn history saver");
    tx
}

fn write(json: Option<String>) {
    let path = History::path();
    match json {
        None => {
            let _ = std::fs::remove_file(&path);
        }
        Some(json) => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            // Write then rename, so a crash never leaves half a file
            let tmp = path.with_extension("json.tmp");
            let ok = std::fs::write(&tmp, json).and_then(|_| {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
                }
                std::fs::rename(&tmp, &path)
            });
            if let Err(e) = ok {
                log::warn!("could not save history: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_dedupes_and_trims() {
        let mut h = History::in_memory(vec!["b", "a"]);
        h.add("a".into(), true, 10);
        assert_eq!(h.items, vec!["a", "b"]);
        h.add("c".into(), true, 2);
        assert_eq!(h.items, vec!["c", "a"]);
        h.add("c".into(), false, 5);
        assert_eq!(h.items, vec!["c", "c", "a"]);
    }

    #[test]
    fn search_matches_all_words_any_order() {
        let h = History::in_memory(vec!["docker compose up -d", "kubectl get pods", "Compose a letter"]);
        assert_eq!(h.search("compose"), vec![0, 2]);
        assert_eq!(h.search("up DOCKER"), vec![0]);
        assert_eq!(h.search(""), vec![0, 1, 2]);
        assert!(h.search("zzz").is_empty());
    }
}
