//! User settings (`settings.json` in the data dir), same keys, defaults and
//! file format as the Python app. Unknown keys from newer or older versions
//! are kept on save.

use std::sync::Mutex;

use indexmap::IndexMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::paths;

fn default_voices() -> IndexMap<String, String> {
    [("nara-mini-v1", "shoon"), ("howard-0.6b", "female")].into_iter().map(|(a, b)| (a.into(), b.into())).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub model_id: String,
    /// "" = best available.
    pub backend: String,
    /// model id → voice id
    pub voices: IndexMap<String, String>,
    /// The voice chosen before the current one, per model.
    pub previous_voices: IndexMap<String, String>,
    pub speed: f64,
    /// Input device name for recording; "" = system default.
    pub microphone: String,
    /// short | normal | long
    pub paragraph_pause: String,
    /// Q8_0 | Q4_K_M (GGUF only)
    pub howard_quant: String,
    pub follow_along: bool,
    pub sleep_minutes: i64,
    /// "" = follow OS, else "my" | "en"
    pub ui_language: String,
    /// auto | light | paper | dusk | night | black
    pub theme: String,
    pub font: String,
    pub font_size: i64,
    pub line_height: f64,
    pub paragraph_spacing: f64,
    /// narrow | normal | wide
    pub margins: String,
    pub justify: bool,
    /// scroll | one | two
    pub layout: String,
    pub dim_rest: bool,
    pub bitrate: i64,
    /// per_chapter | single | both
    pub export_output: String,
    /// pause | slow
    pub export_while_playing: String,
    pub export_folder: String,
    pub background_listening: bool,
    pub onboarded: bool,
    /// "model/backend" → measured real-time factor on this machine
    pub measured_rtf: IndexMap<String, f64>,
    /// x, y, w, h
    pub window: Vec<i64>,
    /// Keys this version does not know about, written back unchanged.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            model_id: "nara-mini-v1".into(),
            backend: String::new(),
            voices: default_voices(),
            previous_voices: IndexMap::new(),
            speed: 1.0,
            microphone: String::new(),
            paragraph_pause: "normal".into(),
            howard_quant: "Q8_0".into(),
            follow_along: true,
            sleep_minutes: 0,
            ui_language: String::new(),
            theme: "auto".into(),
            font: "Noto Sans Myanmar".into(),
            font_size: 20,
            line_height: 2.0,
            paragraph_spacing: 0.8,
            margins: "normal".into(),
            justify: false,
            layout: "scroll".into(),
            dim_rest: false,
            bitrate: 64,
            export_output: "per_chapter".into(),
            export_while_playing: "pause".into(),
            export_folder: String::new(),
            background_listening: false,
            onboarded: false,
            measured_rtf: IndexMap::new(),
            window: Vec::new(),
            extra: Map::new(),
        }
    }
}

impl Settings {
    pub fn voice_for(&self, model_id: &str) -> &str {
        self.voices.get(model_id).map(String::as_str).unwrap_or("")
    }

    pub fn paragraph_pause_seconds(&self) -> f64 {
        match self.paragraph_pause.as_str() {
            "short" => 0.3,
            "long" => 0.9,
            _ => 0.5,
        }
    }

    /// Parse `settings.json` content. A value of the wrong type anywhere gives
    /// the defaults, like the Python loader.
    pub fn from_json(value: Value) -> Self {
        let mut s: Settings = serde_json::from_value(value).unwrap_or_default();
        // Howard's old "Narrator" preset was the Male clip under another name.
        if s.voices.get("howard-0.6b").is_some_and(|v| v == "reference") {
            s.voices.insert("howard-0.6b".into(), "male".into());
        }
        s
    }

    pub fn load() -> Self {
        Self::from_json(paths::read_json(&path(), Value::Object(Map::new())))
    }

    pub fn save(&self) -> std::io::Result<()> {
        static LOCK: Mutex<()> = Mutex::new(());
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        paths::atomic_write_json(&path(), self)
    }
}

fn path() -> std::path::PathBuf {
    paths::data_dir().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_and_partial_file() {
        let s = Settings::from_json(json!({"speed": 1.5, "voices": {"howard-0.6b": "reference"}, "future_key": [1]}));
        assert_eq!(s.speed, 1.5);
        assert_eq!(s.font_size, 20);
        assert_eq!(s.voice_for("howard-0.6b"), "male");
        assert_eq!(s.extra["future_key"], json!([1]));
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["future_key"], json!([1]));
        assert_eq!(back["line_height"], json!(2.0));
    }

    #[test]
    fn wrong_type_falls_back_to_defaults() {
        assert_eq!(Settings::from_json(json!({"speed": "fast"})), Settings::default());
        assert_eq!(Settings::from_json(json!([1, 2])), Settings::default());
    }

    #[test]
    fn same_keys_as_python() {
        // Field order and names of sarphat/settings.py (asdict order).
        let keys: Vec<String> =
            serde_json::to_value(Settings::default()).unwrap().as_object().unwrap().keys().cloned().collect();
        let python = "model_id backend voices previous_voices speed microphone paragraph_pause howard_quant follow_along sleep_minutes ui_language theme font font_size line_height paragraph_spacing margins justify layout dim_rest bitrate export_output export_while_playing export_folder background_listening onboarded measured_rtf window";
        assert_eq!(keys.join(" "), python);
    }
}
