use crate::diarize::{Diarizer, SharedEmbedder, SpeakerEmbedder, TractCampPlus};
use crate::models::resolve_model_path;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;

struct CachedModel {
    key: String,
    models: Arc<tinyasr::Models>,
}

struct CachedDiarizer {
    path: PathBuf,
    embedder: Arc<Mutex<TractCampPlus>>,
}

#[derive(Default)]
pub struct ModelPool {
    cache: Mutex<Option<CachedModel>>,
    diarizer_cache: Mutex<Option<CachedDiarizer>>,
}

impl ModelPool {
    pub fn resolve_model_file(lang_mode: &str, detected: Option<&str>) -> (&'static str, &'static str) {
        match lang_mode {
            "en" => ("en-ru-uk.tzf", "en"),
            "en-fa" => ("en-fa.tzf", "fa"),
            "auto" => match detected {
                Some("en") => ("en-ru-uk.tzf", "en"),
                _ => ("fa.tzf", "fa"),
            },
            _ => ("fa.tzf", "fa"),
        }
    }

    pub fn load(&self, models_dir: &Path, model_file: &str, use_para: bool) -> Result<Arc<tinyasr::Models>, String> {
        self.load_with_bundled(models_dir, None, model_file, use_para)
    }

    pub fn load_with_bundled(
        &self,
        user_dir: &Path,
        bundled_dir: Option<&Path>,
        model_file: &str,
        use_para: bool,
    ) -> Result<Arc<tinyasr::Models>, String> {
        let key = format!("{model_file}|{use_para}");
        {
            let guard = self.cache.lock().unwrap();
            if let Some(ref c) = *guard {
                if c.key == key {
                    return Ok(Arc::clone(&c.models));
                }
            }
        }
        let asr_path = resolve_model_path(user_dir, bundled_dir, model_file)
            .ok_or_else(|| format!("فایل مدل {model_file} پیدا نشد؛ از بخش مدیریت مدل‌ها آن را دانلود کنید."))?;
        let vad_path = resolve_model_path(user_dir, bundled_dir, "silero_vad.onnx")
            .ok_or_else(|| "فایل silero_vad.onnx پیدا نشد؛ از بخش مدیریت مدل‌ها آن را دانلود کنید.".to_string())?;
        let para_path = resolve_model_path(user_dir, bundled_dir, "tinypar.tpar");

        let mut models = tinyasr::Models::load_file(&asr_path, &vad_path)
            .map_err(|e| format!("خطا در بارگذاری مدل {model_file}: {e}"))?;
        if use_para {
            if let Some(ref pp) = para_path {
                let _ = models.set_para_file(Some(pp.as_path()));
            }
        }
        let threads = thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4);
        models.set_threads(threads);

        let arc = Arc::new(models);
        *self.cache.lock().unwrap() = Some(CachedModel {
            key,
            models: Arc::clone(&arc),
        });
        Ok(arc)
    }

    /// Load and cache the optimized CAM++ ONNX graph so subsequent sessions start instantaneously
    pub fn load_diarizer_embedder(
        &self,
        user_dir: &Path,
        bundled_dir: Option<&Path>,
    ) -> Option<Box<dyn SpeakerEmbedder>> {
        let path = resolve_model_path(user_dir, bundled_dir, "campplus.onnx")?;
        {
            let guard = self.diarizer_cache.lock().unwrap();
            if let Some(ref c) = *guard {
                if c.path == path {
                    return Some(Box::new(SharedEmbedder(Arc::clone(&c.embedder))));
                }
            }
        }
        let loaded = TractCampPlus::load(&path).ok()?;
        let arc = Arc::new(Mutex::new(loaded));
        *self.diarizer_cache.lock().unwrap() = Some(CachedDiarizer {
            path,
            embedder: Arc::clone(&arc),
        });
        Some(Box::new(SharedEmbedder(arc)))
    }

    pub fn build_diarizer(
        &self,
        user_dir: &Path,
        bundled_dir: Option<&Path>,
        threshold: f32,
    ) -> Diarizer {
        self.build_diarizer_with_max(user_dir, bundled_dir, threshold, 10)
    }

    pub fn build_diarizer_with_max(
        &self,
        user_dir: &Path,
        bundled_dir: Option<&Path>,
        threshold: f32,
        max_speakers: usize,
    ) -> Diarizer {
        let embedder = self.load_diarizer_embedder(user_dir, bundled_dir);
        Diarizer::with_max_speakers(embedder, threshold, max_speakers)
    }

    pub fn clear_cache(&self) {
        *self.cache.lock().unwrap() = None;
        *self.diarizer_cache.lock().unwrap() = None;
    }
}

pub fn append_words(out: &mut String, words: &[tinyasr::Word]) {
    for w in words {
        if w.text.is_empty() {
            continue;
        }
        let starts_nl = w.text.starts_with('\n');
        let ends_nl = out.ends_with('\n');
        if !out.is_empty() && !w.join && !starts_nl && !ends_nl {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
}

pub fn fmt_srt_time(sec: f32) -> String {
    let ms_total = (sec.max(0.0) * 1000.0).round() as u64;
    let h = ms_total / 3_600_000;
    let m = (ms_total % 3_600_000) / 60_000;
    let s = (ms_total % 60_000) / 1000;
    let ms = ms_total % 1000;
    format!("{h:02}:{m:02}:{s:02},{ms:03}")
}

/// Detect Arabic/Persian script characters for RTL subtitle directionality
pub fn contains_rtl(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '\u{0600}'..='\u{06FF}'
                | '\u{0750}'..='\u{077F}'
                | '\u{08A0}'..='\u{08FF}'
                | '\u{FB50}'..='\u{FDFF}'
                | '\u{FE70}'..='\u{FEFF}'
        )
    })
}

#[derive(Clone, Debug)]
pub struct SrtOptions {
    pub max_words_per_cue: usize,
    pub max_chars_per_line: usize,
    pub max_cue_secs: f32,
    pub rtl_marks: bool,
}

impl Default for SrtOptions {
    fn default() -> Self {
        Self {
            max_words_per_cue: 14,
            max_chars_per_line: 42,
            max_cue_secs: 6.0,
            rtl_marks: true,
        }
    }
}

fn wrap_balanced_two_lines(text: &str, max_chars: usize) -> Vec<String> {
    let trimmed = text.trim();
    let total_chars = trimmed.chars().count();
    if total_chars <= max_chars {
        return vec![trimmed.to_string()];
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    if words.len() < 2 {
        return vec![trimmed.to_string()];
    }
    let target = total_chars / 2;
    let mut best_split = 1usize;
    let mut best_diff = usize::MAX;
    let mut acc = 0usize;
    for (i, w) in words.iter().enumerate().take(words.len() - 1) {
        if i > 0 {
            acc += 1;
        }
        acc += w.chars().count();
        let diff = acc.abs_diff(target);
        if diff < best_diff {
            best_diff = diff;
            best_split = i + 1;
        }
    }
    let line1 = words[..best_split].join(" ");
    let line2 = words[best_split..].join(" ");
    vec![line1, line2]
}

pub fn words_to_srt(items: &[(Option<usize>, tinyasr::Word)]) -> String {
    words_to_srt_with_options(items, &SrtOptions::default())
}

pub fn words_to_srt_with_options(items: &[(Option<usize>, tinyasr::Word)], opts: &SrtOptions) -> String {
    let mut srt = String::new();
    let mut idx = 1usize;
    let mut cue_text = String::new();
    let mut cue_start = 0.0f32;
    let mut cue_end = 0.0f32;
    let mut cue_spk: Option<usize> = None;
    let mut count = 0usize;

    let flush = |srt: &mut String, idx: &mut usize, text: &mut String, spk: Option<usize>, start: f32, end: f32| {
        let cleaned = text.trim();
        if !cleaned.is_empty() {
            let combined = match spk {
                Some(s) => format!("[گوینده {s}] {cleaned}"),
                None => cleaned.to_string(),
            };
            let is_rtl = opts.rtl_marks && contains_rtl(&combined);
            let lines = wrap_balanced_two_lines(&combined, opts.max_chars_per_line);
            let body = if is_rtl {
                lines
                    .into_iter()
                    .map(|l| format!("\u{200F}{l}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                lines.join("\n")
            };
            srt.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                *idx,
                fmt_srt_time(start),
                fmt_srt_time(end.max(start + 0.35)),
                body
            ));
            *idx += 1;
        }
        text.clear();
    };

    for (spk, w) in items {
        let clean = w.text.replace('\n', " ");
        let clean = clean.trim();
        if clean.is_empty() {
            continue;
        }
        if count > 0 && *spk != cue_spk {
            flush(&mut srt, &mut idx, &mut cue_text, cue_spk, cue_start, cue_end);
            count = 0;
        }
        if count == 0 {
            cue_start = w.start;
            cue_spk = *spk;
        }
        if !cue_text.is_empty() && !w.join {
            cue_text.push(' ');
        }
        cue_text.push_str(clean);
        cue_end = w.end;
        count += 1;
        let ends_sent = clean.ends_with('.') || clean.ends_with('?') || clean.ends_with('؟') || clean.ends_with('!');
        let char_len = cue_text.chars().count();
        if count >= opts.max_words_per_cue
            || char_len >= opts.max_chars_per_line * 2
            || (cue_end - cue_start) >= opts.max_cue_secs
            || (ends_sent && count >= 3)
            || w.text.contains('\n')
        {
            flush(&mut srt, &mut idx, &mut cue_text, cue_spk, cue_start, cue_end);
            count = 0;
        }
    }
    if count > 0 {
        flush(&mut srt, &mut idx, &mut cue_text, cue_spk, cue_start, cue_end);
    }
    srt
}
/// Rebuild clean speaker-labeled transcript after 2-pass offline clustering
pub fn rebuild_diarized_transcript(segments: &[(usize, String)]) -> String {
    let mut out = String::new();
    let mut last_spk: usize = 0;
    for (spk, piece) in segments {
        let clean = piece.trim();
        if clean.is_empty() {
            continue;
        }
        if *spk != last_spk {
            last_spk = *spk;
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!("[گوینده {spk}]: "));
        } else if !out.is_empty() && !out.ends_with('\n') {
            out.push(' ');
        }
        out.push_str(clean);
    }
    out
}