use crate::audio::open_capture_stream;
use crate::sys_platform::{self, HudLiveState};
use gv_core::config::AppConfig;
use gv_core::decode::{self, Resampler};
use gv_core::diarize::{self, Diarizer, SpeakerLock};
use gv_core::engine::{self, ModelPool};
use gv_core::library::{
    self, LibraryFolderSummary, LibrarySessionDetail, LibrarySessionView, SaveSessionInput,
    SearchHit, UpdateSessionInput,
};
use gv_core::models;
use gv_core::themes;
use gv_core::tinyasr;
use gv_core::voiceprints::{self, VoiceprintSummary};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static GLOBAL_APP_HANDLE: OnceLock<tauri::AppHandle> = OnceLock::new();

pub fn set_app_handle(handle: tauri::AppHandle) {
    let _ = GLOBAL_APP_HANDLE.set(handle);
}

#[cfg(target_os = "macos")]
pub fn sync_macos_hotkey(app: &tauri::AppHandle, shared: &AppShared) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let _ = app.global_shortcut().unregister_all();
    let (hk, enabled) = {
        let c = shared.config.lock().unwrap();
        (
            c.hotkey.clone(),
            c.dictation_enabled && !shared.hotkey_paused.load(Ordering::Relaxed),
        )
    };
    if !enabled {
        shared.hotkey_ok.store(true, Ordering::Relaxed);
        return;
    }
    if let Some(norm) = sys_platform::to_tauri_shortcut(&hk) {
        let ok = app.global_shortcut().register(norm.as_str()).is_ok();
        shared.hotkey_ok.store(ok, Ordering::Relaxed);
    } else {
        shared.hotkey_ok.store(true, Ordering::Relaxed);
    }
}

#[cfg(target_os = "macos")]
pub fn sync_macos_hud_visibility(shared: &AppShared, live_active: bool) {
    use tauri::Manager;
    if let Some(app) = GLOBAL_APP_HANDLE.get() {
        if let Some(w) = app.get_webview_window("hud") {
            let (enabled, always) = {
                let c = shared.config.lock().unwrap();
                (c.hud_enabled, c.hud_always_visible)
            };
            if enabled && (live_active || always) {
                let _ = w.show();
            } else {
                let _ = w.hide();
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub fn position_macos_hud(w: &tauri::WebviewWindow, preset: &str, custom_xy: Option<(i32, i32)>) {
    if let Some((x, y)) = custom_xy {
        let _ = w.set_position(tauri::Position::Physical(tauri::PhysicalPosition { x, y }));
        return;
    }
    let mon = w
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| w.primary_monitor().ok().flatten());
    if let Some(m) = mon {
        let sz = m.size();
        let pos = m.position();
        let scale = m.scale_factor().max(1.0);
        let hud_w = (274.0 * scale) as i32;
        let hud_h = (56.0 * scale) as i32;
        let margin = (24.0 * scale) as i32;
        let top_margin = (44.0 * scale) as i32;
        let bottom_margin = (72.0 * scale) as i32;
        let sw = sz.width as i32;
        let sh = sz.height as i32;

        let (x, y) = match preset {
            "top-left" => (pos.x + margin, pos.y + top_margin),
            "top-right" => (pos.x + sw - hud_w - margin, pos.y + top_margin),
            "bottom-left" => (pos.x + margin, pos.y + sh - hud_h - bottom_margin),
            "bottom-right" => (pos.x + sw - hud_w - margin, pos.y + sh - hud_h - bottom_margin),
            _ => (pos.x + (sw - hud_w) / 2, pos.y + sh - hud_h - bottom_margin),
        };
        let _ = w.set_position(tauri::Position::Physical(tauri::PhysicalPosition { x, y }));
    } else {
        let _ = w.center();
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DictationEntry {
    pub time: String,
    pub lang: String,
    pub text: String,
}

#[derive(Clone, Serialize)]
pub struct ArchiveItem {
    pub category: String,
    pub name: String,
    pub path: String,
    pub size_kb: f64,
    pub modified: u64,
}

#[derive(Default)]
pub struct FileState {
    pub running: bool,
    pub done: bool,
    pub reset_pending: bool,
    pub phase: String,
    pub current_file: String,
    pub active_lang: String,
    pub progress: f64,
    pub pos_sec: f64,
    pub dur_sec: f64,
    pub rtf: f64,
    pub saved_path: String,
    pub error: String,
    pub transcript: String,
    pub srt: String,
}

#[derive(Default)]
pub struct LiveState {
    pub running: bool,
    pub mode: String,
    pub active_lang: String,
    pub phase: String,
    pub partial: String,
    pub transcript: String,
    pub diarize_active: bool,
    pub speakers_count: usize,
    pub locked_speaker: usize,
    pub locked_name: String,
    pub dropped_count: usize,
    pub reset_pending: bool,
    pub error: String,
}

#[derive(Default)]
pub struct ModelDownloadState {
    pub downloading_id: Option<String>,
    pub pct: u32,
    pub error: String,
}

pub struct AppShared {
    pub config: Mutex<AppConfig>,
    pub config_path: PathBuf,
    pub voiceprints_path: PathBuf,
    pub models_dir: PathBuf,
    pub bundled_models_dir: Option<PathBuf>,
    pub ffmpeg_bin: PathBuf,
    pub mac_sysaudio_bin: Option<PathBuf>,
    pub pool: ModelPool,
    pub file_state: Mutex<FileState>,
    pub file_cancel: AtomicBool,
    pub live_state: Mutex<LiveState>,
    pub live_stop: AtomicBool,
    pub live_lock_req: AtomicUsize,
    pub live_level: AtomicU32,
    pub dictation_log: Mutex<Vec<DictationEntry>>,
    pub model_dl: Mutex<ModelDownloadState>,
    pub hotkey_gen: Arc<AtomicU64>,
    pub hud_pos_gen: Arc<AtomicU64>,
    pub hotkey_ok: AtomicBool,
    pub hotkey_paused: AtomicBool,
}

fn find_resource_subdir(resource_dir: Option<&Path>, sub: &str) -> Option<PathBuf> {
    let rd = resource_dir?;
    let c1 = rd.join("resources").join(sub);
    if c1.exists() {
        return Some(c1);
    }
    let c2 = rd.join(sub);
    if c2.exists() {
        return Some(c2);
    }
    None
}

impl AppShared {
    pub fn new(app_dir: PathBuf, default_outputs: PathBuf, resource_dir: Option<PathBuf>) -> Self {
        let _ = fs::create_dir_all(&app_dir);
        let config_path = app_dir.join("config.json");
        let voiceprints_path = app_dir.join("voiceprints.json");
        let models_dir = app_dir.join("models");
        let _ = fs::create_dir_all(&models_dir);

        let bundled_models_dir = find_resource_subdir(resource_dir.as_deref(), "models");
        let bundled_bin_dir = find_resource_subdir(resource_dir.as_deref(), "bin");

        let ffmpeg_name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
        let ffmpeg_bin = bundled_bin_dir
            .as_ref()
            .map(|d| d.join(ffmpeg_name))
            .filter(|p| p.exists())
            .unwrap_or_else(|| PathBuf::from(ffmpeg_name));

        let mac_sysaudio_bin = bundled_bin_dir
            .as_ref()
            .map(|d| d.join("gv-sysaudio"))
            .filter(|p| p.exists());

        if bundled_models_dir.is_none() {
            let legacy_models = Path::new(r"D:\Javad Voice To Text\models");
            if legacy_models.exists() {
                if let Ok(entries) = fs::read_dir(legacy_models) {
                    for entry in entries.flatten() {
                        let src = entry.path();
                        if src.is_file() {
                            let dst = models_dir.join(entry.file_name());
                            if !dst.exists() {
                                let _ = fs::copy(&src, &dst);
                            }
                        }
                    }
                }
            }
        }

        let config = AppConfig::load(&config_path, &default_outputs);
        Self {
            config: Mutex::new(config),
            config_path,
            voiceprints_path,
            models_dir,
            bundled_models_dir,
            ffmpeg_bin,
            mac_sysaudio_bin,
            pool: ModelPool::default(),
            file_state: Mutex::new(FileState::default()),
            file_cancel: AtomicBool::new(false),
            live_state: Mutex::new(LiveState::default()),
            live_stop: AtomicBool::new(false),
            live_lock_req: AtomicUsize::new(usize::MAX),
            live_level: AtomicU32::new(0),
            dictation_log: Mutex::new(Vec::new()),
            model_dl: Mutex::new(ModelDownloadState::default()),
            hotkey_gen: Arc::new(AtomicU64::new(1)),
            hud_pos_gen: Arc::new(AtomicU64::new(1)),
            hotkey_ok: AtomicBool::new(false),
            hotkey_paused: AtomicBool::new(false),
        }
    }

    pub fn output_subdir(&self, sub: &str) -> PathBuf {
        let base = PathBuf::from(self.config.lock().unwrap().output_dir.clone());
        let dir = base.join(sub);
        let _ = fs::create_dir_all(&dir);
        dir
    }

    pub fn library_root(&self) -> PathBuf {
        self.output_subdir("library")
    }
}

pub fn now_stamp() -> (String, String) {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (format!("{y:04}-{m:02}-{d:02}_{hh:02}-{mm:02}-{ss:02}"), format!("{hh:02}:{mm:02}:{ss:02}"))
}

fn slice_ring(ring: &VecDeque<f32>, ring_start: u64, start_s: f32, end_s: f32) -> Vec<f32> {
    let mut s0 = (start_s.max(0.0) * 16000.0) as u64;
    let mut s1 = (end_s.max(start_s) * 16000.0) as u64;
    // Give short commits (< 1.0s) a small +/- 0.15s padding so CAM++ has enough context
    if s1.saturating_sub(s0) < 16_000 {
        s0 = s0.saturating_sub(2400);
        s1 = s1.saturating_add(2400);
    }
    let len = ring.len() as u64;
    let i0 = s0.saturating_sub(ring_start).min(len) as usize;
    let i1 = s1.saturating_sub(ring_start).min(len) as usize;
    if i1 <= i0 {
        return Vec::new();
    }
    ring.range(i0..i1).copied().collect()
}

fn build_diarizer(shared: &AppShared, threshold: f32, max_speakers: usize) -> Diarizer {
    shared.pool.build_diarizer_with_max(
        &shared.models_dir,
        shared.bundled_models_dir.as_deref(),
        threshold,
        max_speakers,
    )
}

fn probe_duration_any(path: &Path, shared: &AppShared) -> f64 {
    if let Some(d) = decode::probe_duration_native(path) {
        return d;
    }
    let ff = shared.ffmpeg_bin.to_string_lossy().to_string();
    if let Ok(out) = sys_platform::silent_cmd(&ff)
        .args(["-hide_banner", "-i"])
        .arg(path)
        .output()
    {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if let Some(d) = decode::parse_ffmpeg_duration(&stderr) {
            return d;
        }
    }
    0.0
}

pub fn stop_live_session(shared: &AppShared, with_beep: bool) {
    if shared.live_state.lock().unwrap().running {
        shared.live_stop.store(true, Ordering::Relaxed);
        if with_beep {
            sys_platform::beep_stop();
        }
    }
}

pub struct LiveReq {
    pub is_dictation: bool,
    pub paste_mode: bool,
    pub source: String,
    pub lang_mode: String,
    pub beam: usize,
    pub use_para: bool,
    pub diarize: bool,
    pub max_speakers: usize,
    pub voiceprint_id: String,
    pub hotwords: Vec<String>,
}

pub fn start_live_session(shared: Arc<AppShared>, req: LiveReq, with_beep: bool) -> Result<(), String> {
    let mode_tag = if req.is_dictation {
        "dictation"
    } else {
        match req.source.as_str() {
            "system" => "live_system",
            "both" => "live_both",
            _ => "live_mic",
        }
    };

    {
        let mut st = shared.live_state.lock().unwrap();
        if st.running {
            return Err("یک جلسه زنده هم‌اکنون فعال است؛ ابتدا آن را متوقف کنید.".to_string());
        }
        st.running = true;
        st.mode = mode_tag.to_string();
        st.diarize_active = !req.is_dictation && req.diarize;
        st.speakers_count = 0;
        st.locked_speaker = 0;
        st.locked_name.clear();
        st.dropped_count = 0;
        st.error.clear();
        st.partial.clear();
        st.phase = "در حال آماده‌سازی مدل...".to_string();
    }
    shared.live_stop.store(false, Ordering::Relaxed);
    shared.live_lock_req.store(usize::MAX, Ordering::Relaxed);
    shared.live_level.store(0, Ordering::Relaxed);

    if with_beep {
        sys_platform::beep_start();
    }

    let (threshold, vp_threshold, cfg_max_spk) = {
        let c = shared.config.lock().unwrap();
        (c.diarize_threshold, c.voiceprint_threshold, c.max_speakers)
    };
    let max_spk = if req.max_speakers >= 2 { req.max_speakers } else { cfg_max_spk };
    let hud_mode_kind: u8 = if req.is_dictation {
        0
    } else {
        match req.source.as_str() {
            "system" => 2,
            "both" => 3,
            _ => 1,
        }
    };
    let hud_title = format!(
        "{} · {}",
        match hud_mode_kind {
            0 => "Dictate",
            2 => "System",
            3 => "Live All",
            _ => "Live Mic",
        },
        req.lang_mode.to_uppercase()
    );
    sys_platform::update_hud_live(HudLiveState {
        active: true,
        mode_kind: hud_mode_kind,
        title: hud_title.clone(),
        level: 12,
    });
    #[cfg(target_os = "macos")]
    sync_macos_hud_visibility(&shared, true);

    thread::spawn(move || {
        let (model_file, lang_code) = ModelPool::resolve_model_file(&req.lang_mode, None);
        let use_para = req.use_para && !(!req.is_dictation && req.diarize);
        let models = match shared.pool.load_with_bundled(
            &shared.models_dir,
            shared.bundled_models_dir.as_deref(),
            model_file,
            use_para,
        ) {
            Ok(m) => m,
            Err(e) => {
                let mut st = shared.live_state.lock().unwrap();
                st.running = false;
                st.mode = "idle".to_string();
                st.error = e;
                sys_platform::update_hud_live(HudLiveState::default());
                #[cfg(target_os = "macos")]
                sync_macos_hud_visibility(&shared, false);
                return;
            }
        };

        let mut opt = tinyasr::Options::default();
        opt.beam = req.beam;
        let mut session = match tinyasr::Session::new(&models, lang_code, opt) {
            Ok(s) => s,
            Err(e) => {
                let mut st = shared.live_state.lock().unwrap();
                st.running = false;
                st.mode = "idle".to_string();
                st.error = e;
                sys_platform::update_hud_live(HudLiveState::default());
                #[cfg(target_os = "macos")]
                sync_macos_hud_visibility(&shared, false);
                return;
            }
        };
        if !req.hotwords.is_empty() {
            let refs: Vec<&str> = req.hotwords.iter().map(|s| s.as_str()).collect();
            session.set_context_phrases(&refs, tinyasr::DEFAULT_CONTEXT_SCORE);
        }

        let initial_vp = if !req.voiceprint_id.trim().is_empty() {
            voiceprints::get_voiceprint(&shared.voiceprints_path, &req.voiceprint_id)
        } else {
            None
        };
        let has_vp_lock = initial_vp.is_some();
        let need_diarizer = (!req.is_dictation && req.diarize) || has_vp_lock;
        let mut diarizer = if need_diarizer {
            shared.live_state.lock().unwrap().phase = "راه‌اندازی مدل تشخیص گوینده...".to_string();
            Some(build_diarizer(&shared, threshold, max_spk))
        } else {
            None
        };
        let has_diarizer = diarizer.is_some();
        let mut active_lock: Option<SpeakerLock> = initial_vp.as_ref().map(|vp| {
            let impostors = voiceprints::get_other_embeddings(&shared.voiceprints_path, &vp.id);
            SpeakerLock::with_impostors(vp.embedding.clone(), impostors, vp_threshold)
        });
        let mut locked_label: String = initial_vp.map(|v| v.name).unwrap_or_default();
        if !locked_label.is_empty() {
            shared.live_state.lock().unwrap().locked_name = locked_label.clone();
        }

        let mic_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let sys_buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let lvl = Arc::new(AtomicU32::new(0));
        let mut _streams = Vec::new();

        let src_str = if req.is_dictation { "mic" } else { req.source.as_str() };
        if src_str == "mic" || src_str == "both" {
            match open_capture_stream(false, None, Arc::clone(&mic_buf), Arc::clone(&lvl)) {
                Ok(s) => _streams.push(s),
                Err(e) => {
                    let mut st = shared.live_state.lock().unwrap();
                    st.running = false;
                    st.mode = "idle".to_string();
                    st.error = e;
                    sys_platform::update_hud_live(HudLiveState::default());
                    #[cfg(target_os = "macos")]
                    sync_macos_hud_visibility(&shared, false);
                    return;
                }
            }
        }
        if src_str == "system" || src_str == "both" {
            match open_capture_stream(
                true,
                shared.mac_sysaudio_bin.as_deref(),
                Arc::clone(&sys_buf),
                Arc::clone(&lvl),
            ) {
                Ok(s) => _streams.push(s),
                Err(e) => {
                    let mut st = shared.live_state.lock().unwrap();
                    st.running = false;
                    st.mode = "idle".to_string();
                    st.error = e;
                    sys_platform::update_hud_live(HudLiveState::default());
                    #[cfg(target_os = "macos")]
                    sync_macos_hud_visibility(&shared, false);
                    return;
                }
            }
        }

        {
            let mut st = shared.live_state.lock().unwrap();
            st.active_lang = format!("{lang_code} ({model_file})");
            st.phase = if req.is_dictation {
                if req.paste_mode {
                    "تایپ سراسری فعال (حالت درج سریع کلیپ‌بورد)"
                } else {
                    "تایپ سراسری فعال — هرچه بگویید در محل مکان‌نما تایپ می‌شود"
                }
                .to_string()
            } else {
                match src_str {
                    "system" => "استودیو زنده: در حال شنود صدای سیستم".to_string(),
                    "both" => "استودیو زنده: در حال شنود میکروفون + صدای سیستم".to_string(),
                    _ => "استودیو زنده: در حال شنود میکروفون".to_string(),
                }
            };
        }

        let mut typed_any = false;
        let mut last_audio_at = Instant::now();
        let mut silence_fed = 0usize;
        let mut ring: VecDeque<f32> = VecDeque::with_capacity(400_000);
        let mut ring_start: u64 = 0;
        let mut last_spk: usize = 0;
        let silence_80ms = vec![0.0f32; 1280];

        let mut handle_events = |events: Vec<tinyasr::Event>,
                                 ring: &VecDeque<f32>,
                                 ring_start: u64,
                                 diarizer: &mut Option<Diarizer>,
                                 active_lock: &mut Option<SpeakerLock>,
                                 locked_label: &str| {
            for ev in events {
                match ev {
                    tinyasr::Event::Commit(words) => {
                        let mut piece = String::new();
                        engine::append_words(&mut piece, &words);
                        let trimmed = piece.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let s0 = words.first().map(|w| w.start).unwrap_or(0.0);
                        let s1 = words.last().map(|w| w.end).unwrap_or(s0);

                        if let Some(lock) = active_lock.as_mut() {
                            let seg = slice_ring(ring, ring_start, s0, s1);
                            let emb = diarizer
                                .as_mut()
                                .and_then(|d| d.extract_embedding(&seg));
                            if !lock.check(emb.as_deref(), s0, s1, seg.len()).0 {
                                let mut st = shared.live_state.lock().unwrap();
                                st.dropped_count += 1;
                                st.partial.clear();
                                continue;
                            }
                        }

                        if req.is_dictation {
                            let mut to_type = String::new();
                            if typed_any {
                                to_type.push(' ');
                            }
                            to_type.push_str(trimmed);
                            sys_platform::insert_text(&to_type, req.paste_mode);
                            typed_any = true;

                            let (stamp, clock) = now_stamp();
                            {
                                let mut log = shared.dictation_log.lock().unwrap();
                                log.insert(0, DictationEntry {
                                    time: clock.clone(),
                                    lang: lang_code.to_string(),
                                    text: trimmed.to_string(),
                                });
                                if log.len() > 80 {
                                    log.truncate(80);
                                }
                            }
                            let day = &stamp[..10];
                            let log_file = shared.output_subdir("dictation").join(format!("dictation-{day}.txt"));
                            if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log_file) {
                                let _ = writeln!(f, "[{clock}] {trimmed}");
                            }
                            shared.live_state.lock().unwrap().partial.clear();
                        } else {
                            let mut prefix = String::new();
                            let mut spk_cnt = 0usize;
                            if active_lock.is_some() {
                                if req.diarize && !locked_label.is_empty() && last_spk != 999 {
                                    last_spk = 999;
                                    prefix = format!("\n[{locked_label}]: ");
                                }
                                if let Some(d) = diarizer.as_ref() {
                                    spk_cnt = d.speaker_count();
                                }
                            } else if let Some(d) = diarizer.as_mut() {
                                let seg = slice_ring(ring, ring_start, s0, s1);
                                let spk = d.identify(&seg);
                                spk_cnt = d.speaker_count();
                                if spk != last_spk {
                                    last_spk = spk;
                                    prefix = format!("\n[گوینده {spk}]: ");
                                }
                            }
                            let mut st = shared.live_state.lock().unwrap();
                            if spk_cnt > 0 {
                                st.speakers_count = spk_cnt;
                            }
                            if !prefix.is_empty() {
                                if st.transcript.is_empty() {
                                    st.transcript.push_str(prefix.trim_start_matches('\n'));
                                } else {
                                    st.transcript.push_str(&prefix);
                                }
                            } else if !st.transcript.is_empty() && !piece.starts_with('\n') && !st.transcript.ends_with('\n') {
                                st.transcript.push(' ');
                            }
                            st.transcript.push_str(&piece);
                            st.partial.clear();
                        }
                    }
                    tinyasr::Event::Partial { open, tail } => {
                        let mut p = String::new();
                        engine::append_words(&mut p, &open);
                        engine::append_words(&mut p, &tail);
                        shared.live_state.lock().unwrap().partial = p;
                    }
                    tinyasr::Event::Replace(words) if !req.is_dictation && !has_diarizer => {
                        let mut full = String::new();
                        engine::append_words(&mut full, &words);
                        if !full.is_empty() {
                            let mut st = shared.live_state.lock().unwrap();
                            st.transcript = full;
                            st.partial.clear();
                            st.reset_pending = true;
                        }
                    }
                    _ => {}
                }
            }
        };

        let base_phase = shared.live_state.lock().unwrap().phase.clone();
        let mut pending: VecDeque<f32> = VecDeque::with_capacity(64_000);
        let mut last_drain_at = Instant::now();

        let pull_incoming = |pending: &mut VecDeque<f32>| -> usize {
            let before = pending.len();
            match src_str {
                "mic" => {
                    let mut g = mic_buf.lock().unwrap();
                    pending.extend(g.drain(..));
                }
                "system" => {
                    let mut g = sys_buf.lock().unwrap();
                    pending.extend(g.drain(..));
                }
                _ => {
                    let m: Vec<f32> = mic_buf.lock().unwrap().drain(..).collect();
                    let s: Vec<f32> = sys_buf.lock().unwrap().drain(..).collect();
                    let len = m.len().max(s.len());
                    for i in 0..len {
                        let a = m.get(i).copied().unwrap_or(0.0);
                        let b = s.get(i).copied().unwrap_or(0.0);
                        pending.push_back((a + b).clamp(-1.0, 1.0));
                    }
                }
            }
            // Safety ceiling at 5 minutes of audio (~38 MB) so RAM stays bounded while never dropping real audio
            const MAX_PENDING: usize = 16_000 * 300;
            if pending.len() > MAX_PENDING {
                let drop_n = pending.len() - MAX_PENDING;
                pending.drain(..drop_n);
            }
            pending.len().saturating_sub(before)
        };

        while !shared.live_stop.load(Ordering::Relaxed) {
            let lock_cmd = shared.live_lock_req.swap(usize::MAX, Ordering::Relaxed);
            if lock_cmd != usize::MAX {
                if lock_cmd == 0 {
                    active_lock = None;
                    locked_label.clear();
                    let mut st = shared.live_state.lock().unwrap();
                    st.locked_speaker = 0;
                    st.locked_name.clear();
                } else if let Some(ref d) = diarizer {
                    if let Some(cent) = d.centroid(lock_cmd) {
                        let impostors = d.other_centroids(lock_cmd);
                        active_lock = Some(SpeakerLock::with_impostors(cent, impostors, vp_threshold));
                        locked_label = format!("گوینده {lock_cmd}");
                        let mut st = shared.live_state.lock().unwrap();
                        st.locked_speaker = lock_cmd;
                        st.locked_name = locked_label.clone();
                    }
                }
            }

            let cur_lvl = lvl.swap(0, Ordering::Relaxed);
            shared.live_level.store(cur_lvl, Ordering::Relaxed);
            sys_platform::update_hud_live(HudLiveState {
                active: true,
                mode_kind: hud_mode_kind,
                title: hud_title.clone(),
                level: cur_lvl,
            });

            let newly_added = pull_incoming(&mut pending);
            if newly_added > 0 {
                last_audio_at = Instant::now();
                silence_fed = 0;
            }

            // Show transparent queue status if catching up on dense audio (> 2.0s queued)
            if pending.len() > 32_000 {
                let lag_s = pending.len() as f32 / 16_000.0;
                shared.live_state.lock().unwrap().phase = format!(
                    "{base_phase} (در حال همگام‌سازی {lag_s:.1} ثانیه — بدون حذف متن)"
                );
            } else {
                let mut st = shared.live_state.lock().unwrap();
                if st.phase != base_phase {
                    st.phase = base_phase.clone();
                }
            }

            // Adaptive chunking: process 0.25s..0.50s chunks back-to-back with ZERO sleep when queued!
            let ready_to_feed = pending.len() >= 4000
                || (!pending.is_empty() && last_drain_at.elapsed() >= Duration::from_millis(55));

            if ready_to_feed {
                let take_n = if pending.len() >= 16_000 {
                    8000 // Catch-up mode: 0.50s optimal Zipformer batch
                } else {
                    pending.len().min(4800) // Low-latency mode: up to 0.30s
                };
                let chunk: Vec<f32> = pending.drain(..take_n).collect();
                last_drain_at = Instant::now();

                if has_diarizer {
                    ring.extend(chunk.iter().copied());
                    if ring.len() > 640_000 {
                        let drop_n = ring.len() - 640_000;
                        ring.drain(..drop_n);
                        ring_start += drop_n as u64;
                    }
                }
                let evs = session.push(&chunk);
                handle_events(evs, &ring, ring_start, &mut diarizer, &mut active_lock, &locked_label);

                // If more audio is waiting, loop immediately without sleeping!
                if pending.len() >= 4000 {
                    continue;
                }
            } else if pending.is_empty()
                && src_str == "system"
                && last_audio_at.elapsed() > Duration::from_millis(180)
                && silence_fed < 35
            {
                silence_fed += 1;
                if has_diarizer {
                    ring.extend(silence_80ms.iter().copied());
                    if ring.len() > 640_000 {
                        let drop_n = ring.len() - 640_000;
                        ring.drain(..drop_n);
                        ring_start += drop_n as u64;
                    }
                }
                let evs = session.push(&silence_80ms);
                handle_events(evs, &ring, ring_start, &mut diarizer, &mut active_lock, &locked_label);
            }

            thread::sleep(Duration::from_millis(25));
        }

        // Stop capture first, then drain EVERY remaining sample so no words at the end are lost!
        drop(_streams);
        let _ = pull_incoming(&mut pending);
        while !pending.is_empty() {
            let take_n = pending.len().min(8000);
            let chunk: Vec<f32> = pending.drain(..take_n).collect();
            if has_diarizer {
                ring.extend(chunk.iter().copied());
                if ring.len() > 640_000 {
                    let drop_n = ring.len() - 640_000;
                    ring.drain(..drop_n);
                    ring_start += drop_n as u64;
                }
            }
            let evs = session.push(&chunk);
            handle_events(evs, &ring, ring_start, &mut diarizer, &mut active_lock, &locked_label);
        }

        let final_evs = session.finish();
        handle_events(final_evs, &ring, ring_start, &mut diarizer, &mut active_lock, &locked_label);

        shared.live_level.store(0, Ordering::Relaxed);
        sys_platform::update_hud_live(HudLiveState::default());
        #[cfg(target_os = "macos")]
        sync_macos_hud_visibility(&shared, false);
        let mut st = shared.live_state.lock().unwrap();
        st.running = false;
        st.mode = "idle".to_string();
        st.diarize_active = false;
        st.partial.clear();
        st.phase = "آماده".to_string();
    });

    Ok(())
}

// ================= File & Video Streaming =================
pub struct FileJobReq {
    pub files: Vec<PathBuf>,
    pub lang_mode: String,
    pub beam: usize,
    pub use_para: bool,
    pub save_srt: bool,
    pub diarize: bool,
    pub max_speakers: usize,
    pub hotwords: Vec<String>,
    pub target_folder_id: String,
}

fn detect_language_file(path: &Path, shared: &AppShared) -> Result<String, String> {
    let mut pcm = Vec::with_capacity(16_000 * 45);
    let dummy_cancel = AtomicBool::new(false);
    let _ = decode::stream_audio_native(path, &dummy_cancel, |chunk| {
        if pcm.len() < 16_000 * 45 {
            pcm.extend_from_slice(chunk);
        }
    });
    if pcm.is_empty() {
        let ff = shared.ffmpeg_bin.to_string_lossy().to_string();
        if let Ok(out) = sys_platform::silent_cmd(&ff)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-t", "45", "-ac", "1", "-ar", "16000", "-f", "f32le", "pipe:1"])
            .output()
        {
            for ch in out.stdout.chunks_exact(4) {
                pcm.push(f32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
            }
        }
    }
    if pcm.is_empty() {
        return Ok("fa".to_string());
    }
    let lid_path = models::resolve_model_path(
        &shared.models_dir,
        shared.bundled_models_dir.as_deref(),
        "tinylid.bin",
    )
    .ok_or("مدل tinylid.bin نصب نشده است")?;
    let vad_path = models::resolve_model_path(
        &shared.models_dir,
        shared.bundled_models_dir.as_deref(),
        "silero_vad.onnx",
    )
    .ok_or("مدل silero_vad.onnx نصب نشده است")?;
    let lid_bytes = fs::read(lid_path).map_err(|e| e.to_string())?;
    let vad_bytes = fs::read(vad_path).map_err(|e| e.to_string())?;
    let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes).map_err(|e| format!("tinylid: {e:?}"))?;
    lid.set_vad(&vad_bytes).map_err(|e| format!("vad: {e:?}"))?;
    Ok(lid.detect(&pcm, &["fa", "en"]).map(|(l, _)| l).unwrap_or_else(|| "fa".to_string()))
}

fn output_path_for(input: &Path, shared: &AppShared, ext: &str) -> PathBuf {
    let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("transcript");
    let save_mode = shared.config.lock().unwrap().file_save_mode.clone();
    if save_mode == "output_dir" {
        shared.output_subdir("files").join(format!("{stem}.{ext}"))
    } else {
        input.with_extension(ext)
    }
}

pub fn transcribe_single_file(path: &Path, req: &FileJobReq, shared: &AppShared, idx: usize, total: usize) -> Result<(), String> {
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("audio");
    let stem_title = path.file_stem().and_then(|s| s.to_str()).unwrap_or("جلسه").to_string();
    let dur = probe_duration_any(path, shared);

    {
        let mut st = shared.file_state.lock().unwrap();
        st.current_file = format!("({}/{}) {}", idx + 1, total, fname);
        st.dur_sec = dur;
        st.pos_sec = 0.0;
        st.progress = 0.0;
        st.phase = "در حال بارگذاری مدل...".to_string();
    }

    let detected = if req.lang_mode == "auto" {
        shared.file_state.lock().unwrap().phase = "تشخیص خودکار زبان...".to_string();
        Some(detect_language_file(path, shared)?)
    } else {
        None
    };

    let (model_file, lang_code) = ModelPool::resolve_model_file(&req.lang_mode, detected.as_deref());
    let use_para = req.use_para && !req.diarize;
    let models = shared.pool.load_with_bundled(
        &shared.models_dir,
        shared.bundled_models_dir.as_deref(),
        model_file,
        use_para,
    )?;

    let (threshold, cfg_max_spk) = {
        let c = shared.config.lock().unwrap();
        (c.diarize_threshold, c.max_speakers)
    };
    let max_spk = if req.max_speakers >= 2 { req.max_speakers } else { cfg_max_spk };
    let mut diarizer = if req.diarize {
        shared.file_state.lock().unwrap().phase = "بارگذاری مدل تشخیص گوینده...".to_string();
        Some(build_diarizer(shared, threshold, max_spk))
    } else {
        None
    };
    let has_diarizer = diarizer.is_some();

    {
        let mut st = shared.file_state.lock().unwrap();
        let tag = match &diarizer {
            Some(d) if d.is_neural() => " + CAM++",
            Some(_) => " + پایه",
            None => "",
        };
        st.active_lang = format!("{lang_code} ({model_file}){tag}");
        st.phase = "در حال تبدیل صدا به متن...".to_string();
    }

    let mut tx = tinyasr::Transcription::new(&models, lang_code, req.beam)
        .map_err(|e| format!("خطا در ساخت جلسه پردازش: {e}"))?;
    if !req.hotwords.is_empty() {
        let refs: Vec<&str> = req.hotwords.iter().map(|s| s.as_str()).collect();
        tx.set_context_phrases(&refs, tinyasr::DEFAULT_CONTEXT_SCORE);
    }

    let mut ring: VecDeque<f32> = VecDeque::new();
    let mut ring_start: u64 = 0;
    let mut last_spk: usize = 0;
    let mut file_text = String::new();
    let mut all_words: Vec<(Option<usize>, tinyasr::Word)> = Vec::new();
    let mut seg_pieces: Vec<(String, Vec<tinyasr::Word>, Option<Vec<f32>>)> = Vec::new();
    let started = Instant::now();
    let mut samples_fed: u64 = 0;

    if total > 1 {
        let mut st = shared.file_state.lock().unwrap();
        if !st.transcript.is_empty() {
            st.transcript.push_str("\n\n");
        }
        st.transcript.push_str(&format!("===== {} =====\n\n", fname));
    }

    let mut emit_piece = |words: Vec<tinyasr::Word>, ring: &VecDeque<f32>, ring_start: u64, pos: f64| {
        let mut piece = String::new();
        engine::append_words(&mut piece, &words);
        if piece.trim().is_empty() {
            return;
        }
        let mut spk_opt = None;
        let mut prefix = String::new();
        if let Some(ref mut d) = diarizer {
            let s0 = words.first().map(|w| w.start).unwrap_or(0.0);
            let s1 = words.last().map(|w| w.end).unwrap_or(s0);
            let seg = slice_ring(ring, ring_start, s0, s1);
            let (spk, emb_opt) = d.identify_with_emb(&seg);
            spk_opt = Some(spk);
            if spk != last_spk {
                last_spk = spk;
                prefix = format!("\n[گوینده {spk}]: ");
            }
            seg_pieces.push((piece.clone(), words.clone(), emb_opt));
        }

        if !prefix.is_empty() {
            if file_text.is_empty() {
                file_text.push_str(prefix.trim_start_matches('\n'));
            } else {
                file_text.push_str(&prefix);
            }
        } else if !file_text.is_empty() && !piece.starts_with('\n') && !file_text.ends_with('\n') {
            file_text.push(' ');
        }
        file_text.push_str(&piece);

        for w in words {
            all_words.push((spk_opt, w));
        }

        let elapsed = started.elapsed().as_secs_f64().max(0.05);
        let pct = if dur > 0.0 { (pos / dur * 100.0).min(99.5) } else { 0.0 };

        let mut st = shared.file_state.lock().unwrap();
        if !prefix.is_empty() {
            if st.transcript.is_empty() {
                st.transcript.push_str(prefix.trim_start_matches('\n'));
            } else {
                st.transcript.push_str(&prefix);
            }
        } else if !st.transcript.is_empty() && !piece.starts_with('\n') && !st.transcript.ends_with('\n') {
            st.transcript.push(' ');
        }
        st.transcript.push_str(&piece);
        st.pos_sec = pos;
        st.progress = pct;
        st.rtf = pos / elapsed;
    };

    let native_res = decode::stream_audio_native(path, &shared.file_cancel, |chunk| {
        samples_fed += chunk.len() as u64;
        if has_diarizer {
            ring.extend(chunk.iter().copied());
            if ring.len() > 640_000 {
                let drop_n = ring.len() - 640_000;
                ring.drain(..drop_n);
                ring_start += drop_n as u64;
            }
        }
        tx.push(chunk);
        let mut emitted = false;
        while let Some(words) = tx.next() {
            emitted = true;
            let pos = tx.position() as f64;
            emit_piece(words, &ring, ring_start, pos);
        }
        if !emitted && dur > 0.0 {
            let pos = (samples_fed as f64 / 16000.0).min(dur);
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let mut st = shared.file_state.lock().unwrap();
            st.pos_sec = pos;
            st.progress = (pos / dur * 100.0).min(99.0);
            st.rtf = pos / elapsed;
        }
    });

    if native_res.is_err() && !shared.file_cancel.load(Ordering::Relaxed) {
        let ff = shared.ffmpeg_bin.to_string_lossy().to_string();
        let mut child = sys_platform::silent_cmd(&ff)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-ac", "1", "-ar", "16000", "-f", "f32le", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| native_res.unwrap_err())?;

        let mut stdout = child.stdout.take().ok_or("عدم دسترسی به خروجی صدا")?;
        let mut raw_buf = [0u8; 64_000];
        let mut rem: Vec<u8> = Vec::with_capacity(4);
        let mut pcm_buf: Vec<f32> = Vec::with_capacity(16_004);
        let mut _res = Resampler::new(16000, 1);

        loop {
            if shared.file_cancel.load(Ordering::Relaxed) {
                let _ = child.kill();
                break;
            }
            let n = stdout.read(&mut raw_buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            pcm_buf.clear();
            let mut offset = 0usize;
            if !rem.is_empty() {
                while rem.len() < 4 && offset < n {
                    rem.push(raw_buf[offset]);
                    offset += 1;
                }
                if rem.len() == 4 {
                    pcm_buf.push(f32::from_le_bytes([rem[0], rem[1], rem[2], rem[3]]));
                    rem.clear();
                }
            }
            let body = &raw_buf[offset..n];
            let chunks = body.chunks_exact(4);
            rem.extend_from_slice(chunks.remainder());
            for c in chunks {
                pcm_buf.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            }
            if !pcm_buf.is_empty() {
                samples_fed += pcm_buf.len() as u64;
                if has_diarizer {
                    ring.extend(pcm_buf.iter().copied());
                    if ring.len() > 640_000 {
                        let drop_n = ring.len() - 640_000;
                        ring.drain(..drop_n);
                        ring_start += drop_n as u64;
                    }
                }
                tx.push(&pcm_buf);
                let mut emitted = false;
                while let Some(words) = tx.next() {
                    emitted = true;
                    let pos = tx.position() as f64;
                    emit_piece(words, &ring, ring_start, pos);
                }
                if !emitted && dur > 0.0 {
                    let pos = (samples_fed as f64 / 16000.0).min(dur);
                    let elapsed = started.elapsed().as_secs_f64().max(0.05);
                    let mut st = shared.file_state.lock().unwrap();
                    st.pos_sec = pos;
                    st.progress = (pos / dur * 100.0).min(99.0);
                    st.rtf = pos / elapsed;
                }
            }
        }
        let _ = child.wait();
    }

    if !shared.file_cancel.load(Ordering::Relaxed) {
        tx.finish();
        while let Some(words) = tx.next() {
            let pos = tx.position() as f64;
            emit_piece(words, &ring, ring_start, pos);
        }
    }

    let srt_content = if has_diarizer && !seg_pieces.is_empty() && !shared.file_cancel.load(Ordering::Relaxed) {
        shared.file_state.lock().unwrap().phase = "بهینه‌سازی سراسری گویندگان (مرحله دوم)...".to_string();
        let embs: Vec<Option<Vec<f32>>> = seg_pieces.iter().map(|(_, _, e)| e.clone()).collect();
        let labels = diarize::cluster_embeddings_offline(&embs, threshold, max_spk);
        let mut relabeled_segs: Vec<(usize, String)> = Vec::with_capacity(seg_pieces.len());
        let mut relabeled_words: Vec<(Option<usize>, tinyasr::Word)> = Vec::new();
        for ((piece, words, _), spk) in seg_pieces.into_iter().zip(labels.into_iter()) {
            relabeled_segs.push((spk, piece));
            for w in words {
                relabeled_words.push((Some(spk), w));
            }
        }
        file_text = engine::rebuild_diarized_transcript(&relabeled_segs);
        if total == 1 {
            let mut st = shared.file_state.lock().unwrap();
            st.transcript = file_text.clone();
            st.reset_pending = true;
        }
        engine::words_to_srt(&relabeled_words)
    } else {
        engine::words_to_srt(&all_words)
    };
    let final_saved_path = if !req.target_folder_id.trim().is_empty()
        && !shared.file_cancel.load(Ordering::Relaxed)
        && !file_text.trim().is_empty()
    {
        // Auto-save cleanly into chosen Library course folder
        let saved = library::save_session(
            &shared.library_root(),
            SaveSessionInput {
                folder_id: req.target_folder_id.clone(),
                title: stem_title,
                transcript: file_text.clone(),
                srt: srt_content.clone(),
                source: "file".to_string(),
                lang: lang_code.to_string(),
                duration_sec: dur.max(tx.position() as f64),
                tags: Vec::new(),
                notes: String::new(),
            },
        )?;
        saved.view.txt_path
    } else {
        let txt_out = output_path_for(path, shared, "txt");
        fs::write(&txt_out, &file_text).map_err(|e| format!("خطا در ذخیره فایل: {e}"))?;
        if req.save_srt {
            let srt_out = output_path_for(path, shared, "srt");
            let _ = fs::write(&srt_out, &srt_content);
        }
        txt_out.to_string_lossy().to_string()
    };

    let elapsed = started.elapsed().as_secs_f64().max(0.05);
    let mut st = shared.file_state.lock().unwrap();
    st.pos_sec = dur.max(tx.position() as f64);
    st.progress = 100.0;
    st.rtf = st.pos_sec / elapsed;
    st.saved_path = final_saved_path;
    if !st.srt.is_empty() {
        st.srt.push('\n');
    }
    st.srt.push_str(&srt_content);
    Ok(())
}

pub fn list_archive(output_dir: &Path) -> Vec<ArchiveItem> {
    let mut items = Vec::new();
    for cat in ["files", "live", "dictation"] {
        let dir = output_dir.join(cat);
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Ok(meta) = entry.metadata() {
                        let modified = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        items.push(ArchiveItem {
                            category: cat.to_string(),
                            name: entry.file_name().to_string_lossy().to_string(),
                            path: p.to_string_lossy().to_string(),
                            size_kb: (meta.len() as f64 / 1024.0 * 10.0).round() / 10.0,
                            modified,
                        });
                    }
                }
            }
        }
    }
    items.sort_by(|a, b| b.modified.cmp(&a.modified));
    items.truncate(100);
    items
}

// ================= Tauri IPC Commands =================
#[derive(Deserialize)]
pub struct LiveStartDto {
    pub source: String,
    pub lang: String,
    pub beam: usize,
    pub para: bool,
    pub diarize: bool,
    pub profile: String,
    pub extra_words: String,
    #[serde(default)]
    pub target_folder_id: String,
    #[serde(default)]
    pub voiceprint_id: String,
    #[serde(default)]
    pub max_speakers: usize,
}

#[derive(Deserialize)]
pub struct FileStartDto {
    pub files: Vec<String>,
    pub lang: String,
    pub beam: usize,
    pub para: bool,
    pub srt: bool,
    pub diarize: bool,
    pub profile: String,
    pub extra_words: String,
    #[serde(default)]
    pub target_folder_id: String,
    #[serde(default)]
    pub max_speakers: usize,
}

#[derive(Deserialize)]
pub struct FolderUpsertDto {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub hotword_profile: String,
    #[serde(default)]
    pub hotwords_extra: String,
}

fn push_csv_words(words: &mut Vec<String>, csv: &str) {
    for w in csv.split([',', '،', '\n']) {
        let t = w.trim();
        if !t.is_empty() && !words.iter().any(|x| x == t) {
            words.push(t.to_string());
        }
    }
}

fn merge_hotwords(cfg: &AppConfig, shared: &AppShared, profile: &str, extra: &str, folder_id: &str) -> Vec<String> {
    let mut words = cfg.words_for_profile(profile);
    push_csv_words(&mut words, extra);

    if !folder_id.trim().is_empty() {
        if let Some(f) = library::list_folders(&shared.library_root())
            .into_iter()
            .find(|x| x.folder.id == folder_id)
        {
            if !f.folder.hotword_profile.is_empty() {
                for w in cfg.words_for_profile(&f.folder.hotword_profile) {
                    if !words.iter().any(|x| x == &w) {
                        words.push(w);
                    }
                }
            }
            push_csv_words(&mut words, &f.folder.hotwords_extra);
        }
    }
    words
}

// -------- Library IPC Commands --------
#[tauri::command]
pub fn lib_list_folders(state: tauri::State<'_, Arc<AppShared>>) -> Vec<LibraryFolderSummary> {
    library::list_folders(&state.library_root())
}

#[tauri::command]
pub fn lib_create_folder(
    state: tauri::State<'_, Arc<AppShared>>,
    payload: FolderUpsertDto,
) -> Result<LibraryFolderSummary, String> {
    library::create_folder(
        &state.library_root(),
        &payload.name,
        &payload.icon,
        &payload.color,
        &payload.hotword_profile,
        &payload.hotwords_extra,
    )
}

#[tauri::command]
pub fn lib_update_folder(
    state: tauri::State<'_, Arc<AppShared>>,
    payload: FolderUpsertDto,
) -> Result<LibraryFolderSummary, String> {
    library::update_folder(
        &state.library_root(),
        &payload.id,
        &payload.name,
        &payload.icon,
        &payload.color,
        &payload.hotword_profile,
        &payload.hotwords_extra,
    )
}

#[tauri::command]
pub fn lib_delete_folder(
    state: tauri::State<'_, Arc<AppShared>>,
    id: String,
    delete_files: bool,
) -> Result<(), String> {
    library::delete_folder(&state.library_root(), &id, delete_files)
}

#[tauri::command]
pub fn lib_list_sessions(
    state: tauri::State<'_, Arc<AppShared>>,
    folder_filter: String,
) -> Vec<LibrarySessionView> {
    let opt = if folder_filter == "__all__" {
        None
    } else {
        Some(folder_filter.as_str())
    };
    library::list_sessions(&state.library_root(), opt)
}

#[tauri::command]
pub fn lib_get_session(
    state: tauri::State<'_, Arc<AppShared>>,
    id: String,
) -> Result<LibrarySessionDetail, String> {
    library::get_session(&state.library_root(), &id)
}

#[tauri::command]
pub fn lib_save_session(
    state: tauri::State<'_, Arc<AppShared>>,
    payload: SaveSessionInput,
) -> Result<LibrarySessionDetail, String> {
    library::save_session(&state.library_root(), payload)
}

#[tauri::command]
pub fn lib_update_session(
    state: tauri::State<'_, Arc<AppShared>>,
    payload: UpdateSessionInput,
) -> Result<LibrarySessionDetail, String> {
    library::update_session(&state.library_root(), payload)
}

#[tauri::command]
pub fn lib_move_session(
    state: tauri::State<'_, Arc<AppShared>>,
    id: String,
    target_folder_id: String,
) -> Result<LibrarySessionView, String> {
    library::move_session(&state.library_root(), &id, &target_folder_id)
}

#[tauri::command]
pub fn lib_delete_session(
    state: tauri::State<'_, Arc<AppShared>>,
    id: String,
) -> Result<(), String> {
    library::delete_session(&state.library_root(), &id)
}

#[tauri::command]
pub fn lib_rename_speakers(
    state: tauri::State<'_, Arc<AppShared>>,
    id: String,
    mappings: Vec<(String, String)>,
) -> Result<LibrarySessionDetail, String> {
    library::rename_speakers(&state.library_root(), &id, &mappings)
}

#[tauri::command]
pub fn lib_search(state: tauri::State<'_, Arc<AppShared>>, query: String) -> Vec<SearchHit> {
    library::search_sessions(&state.library_root(), &query)
}

#[tauri::command]
pub fn lib_merge_sessions(
    state: tauri::State<'_, Arc<AppShared>>,
    ids: Vec<String>,
    format: String,
) -> Result<String, String> {
    library::merge_sessions(&state.library_root(), &ids, &format)
}

#[tauri::command]
pub fn lib_extract_speaker(
    state: tauri::State<'_, Arc<AppShared>>,
    id: String,
    speaker: String,
    new_title: String,
) -> Result<LibrarySessionDetail, String> {
    library::extract_speaker_as_new_session(&state.library_root(), &id, &speaker, &new_title)
}

#[tauri::command]
pub fn vp_list(state: tauri::State<'_, Arc<AppShared>>) -> Vec<VoiceprintSummary> {
    voiceprints::list_voiceprints(&state.voiceprints_path)
}

#[tauri::command]
pub async fn vp_enroll_mic(
    state: tauri::State<'_, Arc<AppShared>>,
    name: String,
    duration_sec: Option<u32>,
) -> Result<VoiceprintSummary, String> {
    let shared = Arc::clone(&state);
    let secs = duration_sec.unwrap_or(5).clamp(3, 10);
    tauri::async_runtime::spawn_blocking(move || {
        if shared.live_state.lock().unwrap().running {
            return Err("ابتدا استودیو زنده یا تایپ سراسری را متوقف کنید.".to_string());
        }
        let buf = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let lvl = Arc::new(AtomicU32::new(0));
        let stream = open_capture_stream(false, None, Arc::clone(&buf), Arc::clone(&lvl))?;
        let mut pcm: Vec<f32> = Vec::with_capacity(secs as usize * 16_000);
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(secs as u64) {
            thread::sleep(Duration::from_millis(60));
            let cur_lvl = lvl.swap(0, Ordering::Relaxed);
            shared.live_level.store(cur_lvl, Ordering::Relaxed);
            pcm.extend(buf.lock().unwrap().drain(..));
        }
        drop(stream);
        shared.live_level.store(0, Ordering::Relaxed);
        let mut emb = shared
            .pool
            .load_diarizer_embedder(&shared.models_dir, shared.bundled_models_dir.as_deref())
            .ok_or_else(|| "مدل عصبی CAM++ نصب یا آماده نیست.".to_string())?;
        voiceprints::enroll_voiceprint(&shared.voiceprints_path, &name, &pcm, emb.as_mut())
    })
    .await
    .map_err(|e| format!("خطا در ثبت صدا: {e}"))?
}

#[tauri::command]
pub fn vp_rename(
    state: tauri::State<'_, Arc<AppShared>>,
    id: String,
    new_name: String,
) -> Result<VoiceprintSummary, String> {
    voiceprints::rename_voiceprint(&state.voiceprints_path, &id, &new_name)
}

#[tauri::command]
pub fn vp_delete(state: tauri::State<'_, Arc<AppShared>>, id: String) -> Result<(), String> {
    voiceprints::delete_voiceprint(&state.voiceprints_path, &id)?;
    let mut c = state.config.lock().unwrap();
    if c.dictation_voiceprint_id == id {
        c.dictation_voiceprint_id.clear();
        let _ = c.save(&state.config_path);
    }
    Ok(())
}

#[tauri::command]
pub fn live_lock_speaker(state: tauri::State<'_, Arc<AppShared>>, speaker_num: usize) {
    state.live_lock_req.store(speaker_num, Ordering::Relaxed);
}

#[tauri::command]
pub fn lib_open_root(state: tauri::State<'_, Arc<AppShared>>) {
    let dir = state.library_root();
    sys_platform::reveal_in_explorer(&dir.to_string_lossy());
}

// -------- Core App IPC Commands --------
#[tauri::command]
pub fn get_themes() -> serde_json::Value {
    serde_json::to_value(themes::list_palettes()).unwrap_or_else(|_| serde_json::json!([]))
}

#[tauri::command]
pub fn get_platform_info() -> serde_json::Value {
    serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "version": env!("CARGO_PKG_VERSION")
    })
}

#[tauri::command]
pub fn open_macos_privacy_settings(kind: String) {
    sys_platform::open_macos_privacy_pane(&kind);
}

#[tauri::command]
pub fn get_config(state: tauri::State<'_, Arc<AppShared>>) -> serde_json::Value {
    let cfg = state.config.lock().unwrap().clone();
    serde_json::json!({
        "config": cfg,
        "hotkey_ok": state.hotkey_ok.load(Ordering::Relaxed)
    })
}

#[tauri::command]
pub fn save_config(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<AppShared>>,
    mut new_cfg: AppConfig,
) -> Result<(), String> {
    let _ = &app;
    new_cfg.sanitize();
    let pos_changed = {
        let old = state.config.lock().unwrap();
        if old.hud_position == new_cfg.hud_position && new_cfg.hud_x.is_none() {
            new_cfg.hud_x = old.hud_x;
            new_cfg.hud_y = old.hud_y;
            false
        } else if old.hud_position != new_cfg.hud_position {
            new_cfg.hud_x = None;
            new_cfg.hud_y = None;
            true
        } else {
            false
        }
    };
    let preset_for_mac = new_cfg.hud_position.clone();
    new_cfg.save(&state.config_path)?;
    *state.config.lock().unwrap() = new_cfg;
    state.hotkey_gen.fetch_add(1, Ordering::Relaxed);
    if pos_changed {
        state.hud_pos_gen.fetch_add(1, Ordering::Relaxed);
    }
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        sync_macos_hotkey(&app, &state);
        let active = state.live_state.lock().unwrap().running;
        sync_macos_hud_visibility(&state, active);
        if pos_changed {
            if let Some(w) = app.get_webview_window("hud") {
                position_macos_hud(&w, &preset_for_mac, None);
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = preset_for_mac;
    Ok(())
}

#[tauri::command]
pub fn set_hotkey_paused(app: tauri::AppHandle, state: tauri::State<'_, Arc<AppShared>>, paused: bool) {
    let _ = &app;
    state.hotkey_paused.store(paused, Ordering::Relaxed);
    state.hotkey_gen.fetch_add(1, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    sync_macos_hotkey(&app, &state);
}

#[tauri::command]
pub fn reset_hud_pos(app: tauri::AppHandle, state: tauri::State<'_, Arc<AppShared>>) {
    let _ = &app;
    let preset = {
        let mut c = state.config.lock().unwrap();
        c.hud_x = None;
        c.hud_y = None;
        let _ = c.save(&state.config_path);
        c.hud_position.clone()
    };
    state.hud_pos_gen.fetch_add(1, Ordering::Relaxed);
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        if let Some(w) = app.get_webview_window("hud") {
            position_macos_hud(&w, &preset, None);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = preset;
}

#[tauri::command]
pub fn get_hud_state(state: tauri::State<'_, Arc<AppShared>>) -> serde_json::Value {
    let live = sys_platform::get_hud_live();
    let cfg = state.config.lock().unwrap();
    let tok = themes::resolve_tokens(&cfg.color_scheme, cfg.theme == "dark");
    serde_json::json!({
        "active": live.active,
        "mode_kind": live.mode_kind,
        "title": live.title,
        "level": live.level,
        "dark": cfg.theme == "dark",
        "scheme": cfg.color_scheme,
        "tokens": tok,
        "ready_lang": cfg.dictation_lang
    })
}

pub fn toggle_dictation_core(shared: &Arc<AppShared>, check_enabled: bool) -> Result<bool, String> {
    let running = shared.live_state.lock().unwrap().running;
    if running {
        stop_live_session(shared, true);
        Ok(false)
    } else {
        let cfg = shared.config.lock().unwrap().clone();
        if check_enabled && !cfg.dictation_enabled {
            return Ok(false);
        }
        let req = LiveReq {
            is_dictation: true,
            paste_mode: cfg.dictation_paste_mode,
            source: "mic".to_string(),
            lang_mode: cfg.dictation_lang.clone(),
            beam: cfg.dictation_beam.max(1),
            use_para: false,
            diarize: false,
            max_speakers: cfg.max_speakers,
            voiceprint_id: cfg.dictation_voiceprint_id.clone(),
            hotwords: cfg.words_for_profile(&cfg.dictation_hotword_profile),
        };
        start_live_session(Arc::clone(shared), req, true)?;
        Ok(true)
    }
}

#[tauri::command]
pub fn toggle_dictation(state: tauri::State<'_, Arc<AppShared>>) -> Result<bool, String> {
    toggle_dictation_core(&state, false)
}

#[tauri::command]
pub fn get_dictation_log(state: tauri::State<'_, Arc<AppShared>>) -> Vec<DictationEntry> {
    state.dictation_log.lock().unwrap().clone()
}

#[tauri::command]
pub fn clear_dictation_log(state: tauri::State<'_, Arc<AppShared>>) {
    state.dictation_log.lock().unwrap().clear();
}

#[tauri::command]
pub fn start_live(state: tauri::State<'_, Arc<AppShared>>, payload: LiveStartDto) -> Result<(), String> {
    let cfg = state.config.lock().unwrap().clone();
    let hotwords = merge_hotwords(&cfg, &state, &payload.profile, &payload.extra_words, &payload.target_folder_id);
    let req = LiveReq {
        is_dictation: false,
        paste_mode: false,
        source: payload.source,
        lang_mode: payload.lang,
        beam: payload.beam.max(1),
        use_para: payload.para,
        diarize: payload.diarize,
        max_speakers: payload.max_speakers,
        voiceprint_id: payload.voiceprint_id,
        hotwords,
    };
    start_live_session(Arc::clone(&state), req, false)
}

#[tauri::command]
pub fn stop_live(state: tauri::State<'_, Arc<AppShared>>) {
    stop_live_session(&state, false);
}

#[tauri::command]
pub fn clear_live(state: tauri::State<'_, Arc<AppShared>>) {
    let mut st = state.live_state.lock().unwrap();
    st.transcript.clear();
    st.partial.clear();
    st.error.clear();
    st.reset_pending = true;
}

#[tauri::command]
pub fn save_live_archive(state: tauri::State<'_, Arc<AppShared>>) -> Result<String, String> {
    let text = state.live_state.lock().unwrap().transcript.clone();
    if text.trim().is_empty() {
        return Err("متنی برای ذخیره وجود ندارد".to_string());
    }
    let (stamp, _) = now_stamp();
    let out = state.output_subdir("live").join(format!("live-{stamp}.txt"));
    fs::write(&out, text).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().to_string())
}

#[tauri::command]
pub fn start_file_job(state: tauri::State<'_, Arc<AppShared>>, payload: FileStartDto) -> Result<(), String> {
    if payload.files.is_empty() {
        return Err("فایلی انتخاب نشده است".to_string());
    }
    {
        let mut st = state.file_state.lock().unwrap();
        if st.running {
            return Err("پردازش فایل دیگری در حال اجرا است".to_string());
        }
        *st = FileState {
            running: true,
            phase: "در حال آماده‌سازی...".to_string(),
            ..Default::default()
        };
    }
    state.file_cancel.store(false, Ordering::Relaxed);
    let cfg = state.config.lock().unwrap().clone();
    let hotwords = merge_hotwords(&cfg, &state, &payload.profile, &payload.extra_words, &payload.target_folder_id);
    let req = FileJobReq {
        files: payload.files.into_iter().map(PathBuf::from).collect(),
        lang_mode: payload.lang,
        beam: payload.beam.max(1),
        use_para: payload.para,
        save_srt: payload.srt,
        diarize: payload.diarize,
        max_speakers: payload.max_speakers,
        hotwords,
        target_folder_id: payload.target_folder_id,
    };
    let sh = Arc::clone(&state);
    thread::spawn(move || {
        let total = req.files.len();
        for (i, f) in req.files.iter().enumerate() {
            if sh.file_cancel.load(Ordering::Relaxed) {
                break;
            }
            if let Err(e) = transcribe_single_file(f, &req, &sh, i, total) {
                sh.file_state.lock().unwrap().error = e;
                break;
            }
        }
        let mut st = sh.file_state.lock().unwrap();
        st.running = false;
        st.done = !sh.file_cancel.load(Ordering::Relaxed) && st.error.is_empty();
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_file_job(state: tauri::State<'_, Arc<AppShared>>) {
    state.file_cancel.store(true, Ordering::Relaxed);
}

#[tauri::command]
pub fn get_file_srt(state: tauri::State<'_, Arc<AppShared>>) -> String {
    state.file_state.lock().unwrap().srt.clone()
}

#[tauri::command]
pub fn get_state(state: tauri::State<'_, Arc<AppShared>>, live_since: usize, file_since: usize) -> serde_json::Value {
    let mut lv = state.live_state.lock().unwrap();
    let l_len = lv.transcript.len();
    let reset = lv.reset_pending || live_since > l_len;
    lv.reset_pending = false;
    let (l_delta, l_full) = if reset {
        ("", lv.transcript.as_str())
    } else if lv.transcript.is_char_boundary(live_since) {
        (&lv.transcript[live_since..], "")
    } else {
        ("", "")
    };
    let lj = serde_json::json!({
        "running": lv.running,
        "mode": lv.mode,
        "active_lang": lv.active_lang,
        "phase": lv.phase,
        "level": state.live_level.load(Ordering::Relaxed),
        "partial": lv.partial,
        "diarize_active": lv.diarize_active,
        "speakers_count": lv.speakers_count,
        "locked_speaker": lv.locked_speaker,
        "locked_name": lv.locked_name,
        "dropped_count": lv.dropped_count,
        "error": lv.error,
        "reset": reset,
        "total_len": l_len,
        "delta": l_delta,
        "full_text": l_full
    });
    drop(lv);

    let mut fl = state.file_state.lock().unwrap();
    let f_len = fl.transcript.len();
    let f_reset = fl.reset_pending || file_since > f_len;
    fl.reset_pending = false;
    let (f_delta, f_full) = if f_reset {
        ("", fl.transcript.as_str())
    } else if fl.transcript.is_char_boundary(file_since) {
        (&fl.transcript[file_since..], "")
    } else {
        ("", "")
    };
    let fj = serde_json::json!({
        "running": fl.running,
        "done": fl.done,
        "reset": f_reset,
        "full_text": f_full,
        "phase": fl.phase,
        "current_file": fl.current_file,
        "active_lang": fl.active_lang,
        "progress": fl.progress,
        "pos_sec": fl.pos_sec,
        "dur_sec": fl.dur_sec,
        "rtf": fl.rtf,
        "saved_path": fl.saved_path,
        "error": fl.error,
        "total_len": f_len,
        "delta": f_delta,
        "has_srt": !fl.srt.is_empty()
    });
    drop(fl);

    let cfg = state.config.lock().unwrap();
    let d_count = state.dictation_log.lock().unwrap().len();
    serde_json::json!({
        "live": lj,
        "file": fj,
        "dictation_count": d_count,
        "dictation_enabled": cfg.dictation_enabled,
        "hotkey": cfg.hotkey,
        "hotkey_ok": state.hotkey_ok.load(Ordering::Relaxed)
    })
}

#[tauri::command]
pub fn list_models(state: tauri::State<'_, Arc<AppShared>>) -> serde_json::Value {
    let items = models::list_status_with_bundled(&state.models_dir, state.bundled_models_dir.as_deref());
    let dl = state.model_dl.lock().unwrap();
    serde_json::json!({
        "models": items,
        "downloading_id": dl.downloading_id,
        "pct": dl.pct,
        "error": dl.error
    })
}

#[tauri::command]
pub fn download_model_cmd(state: tauri::State<'_, Arc<AppShared>>, id: String) -> Result<(), String> {
    {
        let mut dl = state.model_dl.lock().unwrap();
        if dl.downloading_id.is_some() {
            return Err("دانلود مدل دیگری در حال انجام است".to_string());
        }
        dl.downloading_id = Some(id.clone());
        dl.pct = 0;
        dl.error.clear();
    }
    let sh = Arc::clone(&state);
    thread::spawn(move || {
        let res = models::download_model(&sh.models_dir, &id, |done, total| {
            let pct = if total > 0 { ((done * 100) / total).min(100) as u32 } else { 50 };
            sh.model_dl.lock().unwrap().pct = pct;
        });
        let mut dl = sh.model_dl.lock().unwrap();
        dl.downloading_id = None;
        if let Err(e) = res {
            dl.error = e;
        } else {
            dl.pct = 100;
        }
    });
    Ok(())
}

#[tauri::command]
pub fn get_archive(state: tauri::State<'_, Arc<AppShared>>) -> Vec<ArchiveItem> {
    let out_dir = PathBuf::from(state.config.lock().unwrap().output_dir.clone());
    list_archive(&out_dir)
}

#[tauri::command]
pub fn pick_files_native() -> Vec<String> {
    rfd::FileDialog::new()
        .add_filter("Audio & Video", &["mp3", "wav", "ogg", "opus", "m4a", "aac", "flac", "mp4", "mkv", "webm", "mov", "avi"])
        .pick_files()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect()
}

#[tauri::command]
pub fn pick_folder_native(initial: String) -> Option<String> {
    let mut dlg = rfd::FileDialog::new();
    if !initial.is_empty() && Path::new(&initial).exists() {
        dlg = dlg.set_directory(&initial);
    }
    dlg.pick_folder().map(|p| p.to_string_lossy().to_string())
}

#[tauri::command]
pub fn reveal_path(path: String) {
    sys_platform::reveal_in_explorer(&path);
}

#[tauri::command]
pub fn open_file_path(path: String) {
    sys_platform::open_file_default(&path);
}

#[tauri::command]
pub fn save_text_dialog(default_name: String, content: String) -> Result<bool, String> {
    if let Some(p) = rfd::FileDialog::new().set_file_name(&default_name).save_file() {
        fs::write(p, content).map_err(|e| e.to_string())?;
        Ok(true)
    } else {
        Ok(false)
    }
}