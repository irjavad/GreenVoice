use crate::themes;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HotwordProfile {
    pub name: String,
    pub words: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: String,
    pub color_scheme: String,
    pub font_size: u8,
    pub hotkey: String,
    pub dictation_enabled: bool,
    pub dictation_lang: String,
    pub dictation_beam: usize,
    pub dictation_paste_mode: bool,
    pub dictation_hotword_profile: String,
    pub hud_enabled: bool,
    pub hud_always_visible: bool,
    pub hud_position: String,
    pub hud_x: Option<i32>,
    pub hud_y: Option<i32>,
    pub output_dir: String,
    pub file_save_mode: String,
    pub diarize_threshold: f32,
    pub max_speakers: usize,
    pub dictation_voiceprint_id: String,
    pub voiceprint_threshold: f32,
    pub hotword_profiles: Vec<HotwordProfile>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: "light".to_string(),
            color_scheme: "emerald".to_string(),
            font_size: 15,
            hotkey: "ctrl+g".to_string(),
            dictation_enabled: true,
            dictation_lang: "fa".to_string(),
            dictation_beam: 4,
            dictation_paste_mode: false,
            dictation_hotword_profile: String::new(),
            hud_enabled: true,
            hud_always_visible: true,
            hud_position: "bottom-center".to_string(),
            hud_x: None,
            hud_y: None,
            output_dir: String::new(),
            file_save_mode: "next_to_file".to_string(),
            diarize_threshold: 0.50,
            max_speakers: 10,
            dictation_voiceprint_id: String::new(),
            voiceprint_threshold: 0.48,
            hotword_profiles: vec![
                HotwordProfile {
                    name: "عمومی".to_string(),
                    words: vec!["گرین ویس".to_string(), "تلگرام".to_string()],
                },
                HotwordProfile {
                    name: "فنی و برنامه‌نویسی".to_string(),
                    words: vec!["Rust".to_string(), "GitHub".to_string(), "Tauri".to_string(), "ONNX".to_string()],
                },
            ],
        }
    }
}

impl AppConfig {
    pub fn sanitize(&mut self) {
        self.theme = if self.theme == "dark" {
            "dark".to_string()
        } else {
            "light".to_string()
        };
        self.color_scheme = themes::find_palette(&self.color_scheme).id.to_string();
        self.font_size = self.font_size.clamp(12, 22);
        self.diarize_threshold = self.diarize_threshold.clamp(0.30, 0.80);
        self.max_speakers = self.max_speakers.clamp(2, 20);
        self.voiceprint_threshold = self.voiceprint_threshold.clamp(0.30, 0.75);
    }

    pub fn load(path: &Path, default_output: &Path) -> Self {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
                if cfg.output_dir.trim().is_empty() {
                    cfg.output_dir = default_output.to_string_lossy().to_string();
                }
                cfg.sanitize();
                return cfg;
            }
        }
        let mut cfg = Self::default();
        cfg.output_dir = default_output.to_string_lossy().to_string();
        let _ = cfg.save(path);
        cfg
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let pretty = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, pretty).map_err(|e| e.to_string())
    }

    pub fn words_for_profile(&self, profile_name: &str) -> Vec<String> {
        let name = profile_name.trim();
        if name.is_empty() {
            return Vec::new();
        }
        self.hotword_profiles
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.words.clone())
            .unwrap_or_default()
    }
}