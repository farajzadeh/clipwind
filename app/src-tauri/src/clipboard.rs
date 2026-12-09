//! Watches the clipboard and sets it. One thread owns the arboard handle,
//! because on Linux the process that set the clipboard has to keep serving it.

use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

pub enum Request {
    Set(String),
}

/// Starts the watcher. `on_copy` runs on the watcher thread for each new copy.
pub fn spawn(on_copy: impl Fn(String) + Send + 'static) -> Sender<Request> {
    let (tx, rx) = mpsc::channel::<Request>();
    std::thread::Builder::new()
        .name("clipboard".into())
        .spawn(move || {
            let mut cb = loop {
                match arboard::Clipboard::new() {
                    Ok(cb) => break cb,
                    Err(e) => {
                        log::warn!("clipboard unavailable ({e}), retrying");
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            };
            // Whatever is on the clipboard at startup is not a new copy
            let mut last = cb.get_text().ok();
            loop {
                match rx.recv_timeout(Duration::from_millis(300)) {
                    Ok(Request::Set(text)) => {
                        if let Err(e) = cb.set_text(text.clone()) {
                            log::warn!("could not set clipboard: {e}");
                        }
                        last = Some(text); // our own write is not a copy
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        if let Ok(text) = cb.get_text() {
                            if last.as_ref() != Some(&text) {
                                last = Some(text.clone());
                                on_copy(text);
                            }
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })
        .expect("spawn clipboard thread");
    tx
}
