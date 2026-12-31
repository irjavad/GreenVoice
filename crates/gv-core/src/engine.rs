use crate::models::resolve_model_path;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

struct CachedModel {
    key: String,
    models: Arc<tinyasr::Models>,
}

#[derive(Default)]
pub struct ModelPool {
    cache: Mutex<Option<CachedModel>>,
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

pub fn words_to_srt(items: &[(Option<usize>, tinyasr::Word)]) -> String {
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
            let line = match spk {
                Some(s) => format!("[گوینده {s}] {cleaned}"),
                None => cleaned.to_string(),
            };
            srt.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                *idx,
                fmt_srt_time(start),
                fmt_srt_time(end.max(start + 0.3)),
                line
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
        if count >= 12 || (cue_end - cue_start) >= 6.0 || ends_sent || w.text.contains('\n') {
            flush(&mut srt, &mut idx, &mut cue_text, cue_spk, cue_start, cue_end);
            count = 0;
        }
    }
    if count > 0 {
        flush(&mut srt, &mut idx, &mut cue_text, cue_spk, cue_start, cue_end);
    }
    srt
}