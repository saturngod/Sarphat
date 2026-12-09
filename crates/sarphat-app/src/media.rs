//! Media keys and Now Playing (macOS) / MPRIS (Linux) through souvlaki.
//! Port of `sarphat/ui/os_media.py`. Windows SMTC needs the window handle and
//! is not wired up yet.

use crate::app::{Bus, UiEvent};

#[derive(Clone, Copy, Debug)]
pub enum MediaKey {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    Stop,
}

#[cfg(not(windows))]
pub struct Media(Option<souvlaki::MediaControls>, String);

#[cfg(windows)]
pub struct Media;

impl Media {
    #[cfg(not(windows))]
    pub fn new(bus: Bus) -> Self {
        use souvlaki::{MediaControlEvent as E, MediaControls, PlatformConfig};
        let cfg = PlatformConfig { dbus_name: "sarphat", display_name: "Sarphat", hwnd: None };
        let mut controls = MediaControls::new(cfg).ok();
        if let Some(c) = controls.as_mut() {
            let r = c.attach(move |e| {
                let key = match e {
                    E::Play => MediaKey::Play,
                    E::Pause => MediaKey::Pause,
                    E::Toggle => MediaKey::Toggle,
                    E::Next => MediaKey::Next,
                    E::Previous => MediaKey::Previous,
                    E::Stop => MediaKey::Stop,
                    _ => return,
                };
                bus.push(UiEvent::Media(key));
            });
            if r.is_err() {
                controls = None;
            }
        }
        Media(controls, String::new())
    }

    #[cfg(windows)]
    pub fn new(_bus: Bus) -> Self {
        Media
    }

    /// Update Now Playing; cheap to call often (only sends changes).
    #[cfg(not(windows))]
    pub fn update(&mut self, title: &str, chapter: &str, author: &str, playing: Option<bool>) {
        use souvlaki::{MediaMetadata, MediaPlayback};
        let Some(c) = self.0.as_mut() else { return };
        let key = format!("{title}\u{1}{chapter}\u{1}{author}\u{1}{playing:?}");
        if key == self.1 {
            return;
        }
        self.1 = key;
        let _ = c.set_metadata(MediaMetadata {
            title: Some(chapter),
            album: Some(title),
            artist: Some(author),
            ..Default::default()
        });
        let _ = c.set_playback(match playing {
            Some(true) => MediaPlayback::Playing { progress: None },
            Some(false) => MediaPlayback::Paused { progress: None },
            None => MediaPlayback::Stopped,
        });
    }

    #[cfg(windows)]
    pub fn update(&mut self, _title: &str, _chapter: &str, _author: &str, _playing: Option<bool>) {}
}
