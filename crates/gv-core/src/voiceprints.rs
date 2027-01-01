use crate::diarize::{l2_normalize, SpeakerEmbedder};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static VP_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Voiceprint {
    pub id: String,
    pub name: String,
    pub embedding: Vec<f32>,
    pub duration_sec: f32,
    pub created_at: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct VoiceprintSummary {
    pub id: String,
    pub name: String,
    pub duration_sec: f32,
    pub created_at: u64,
    pub dim: usize,
}

impl Voiceprint {
    pub fn summary(&self) -> VoiceprintSummary {
        VoiceprintSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            duration_sec: self.duration_sec,
            created_at: self.created_at,
            dim: self.embedding.len(),
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn load_all(path: &Path) -> Vec<Voiceprint> {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(list) = serde_json::from_str::<Vec<Voiceprint>>(&raw) {
            return list;
        }
    }
    Vec::new()
}

fn save_all(path: &Path, list: &[Voiceprint]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let pretty = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    fs::write(&tmp, pretty).map_err(|e| format!("ذخیره پروفایل صدا ناموفق بود: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| format!("ثبت پروفایل صدا ناموفق بود: {e}"))?;
    Ok(())
}

/// Computes a high-accuracy averaged CAM++ voiceprint across up to 4 active-speech windows
pub fn extract_multi_window_embedding(
    pcm_16k: &[f32],
    embedder: &mut dyn SpeakerEmbedder,
) -> Result<Vec<f32>, String> {
    if pcm_16k.len() < 16_000 {
        return Err("صدا خیلی کوتاه است؛ لطفاً حداقل ۳ تا ۵ ثانیه واضح صحبت کنید.".to_string());
    }

    let rms = |s: &[f32]| -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    };

    if rms(pcm_16k) < 0.003 {
        return Err("صدایی در میکروفون دریافت نشد؛ لطفاً نزدیک‌تر به میکروفون صحبت کنید.".to_string());
    }

    let win_len = 32_000usize; // 2.0 seconds (matches CAM++ 200-frame window cleanly)
    let mut windows: Vec<&[f32]> = Vec::new();
    if pcm_16k.len() <= win_len {
        windows.push(pcm_16k);
    } else {
        let max_windows = 4usize;
        let span = pcm_16k.len() - win_len;
        let count = ((pcm_16k.len() / 16_000).clamp(2, max_windows)).min(max_windows);
        for i in 0..count {
            let start = if count == 1 { 0 } else { (span * i) / (count - 1) };
            let slice = &pcm_16k[start..start + win_len];
            if rms(slice) >= 0.004 {
                windows.push(slice);
            }
        }
        if windows.is_empty() {
            windows.push(&pcm_16k[span / 2..span / 2 + win_len]);
        }
    }

    let mut acc: Vec<f32> = Vec::new();
    let mut used = 0usize;
    for w in windows {
        if let Some(emb) = embedder.embed(w) {
            if acc.is_empty() {
                acc = emb;
            } else if acc.len() == emb.len() {
                for (a, b) in acc.iter_mut().zip(emb.iter()) {
                    *a += *b;
                }
            }
            used += 1;
        }
    }

    if used == 0 || acc.is_empty() {
        return Err("استخراج اثر انگشت صوتی با مدل CAM++ ناموفق بود.".to_string());
    }
    l2_normalize(&mut acc);
    Ok(acc)
}

pub fn list_voiceprints(path: &Path) -> Vec<VoiceprintSummary> {
    let mut list = load_all(path);
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    list.into_iter().map(|v| v.summary()).collect()
}

pub fn get_voiceprint(path: &Path, id: &str) -> Option<Voiceprint> {
    load_all(path).into_iter().find(|v| v.id == id)
}

/// Return all OTHER enrolled voiceprints' embeddings to act as competitive contrast/impostors
pub fn get_other_embeddings(path: &Path, exclude_id: &str) -> Vec<Vec<f32>> {
    load_all(path)
        .into_iter()
        .filter(|v| v.id != exclude_id && !v.embedding.is_empty())
        .map(|v| v.embedding)
        .collect()
}

pub fn enroll_voiceprint(
    path: &Path,
    name: &str,
    pcm_16k: &[f32],
    embedder: &mut dyn SpeakerEmbedder,
) -> Result<VoiceprintSummary, String> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err("نام پروفایل صدا نمی‌تواند خالی باشد".to_string());
    }
    let emb = extract_multi_window_embedding(pcm_16k, embedder)?;
    let dur = (pcm_16k.len() as f32) / 16000.0;
    enroll_from_embedding(path, clean, emb, dur)
}

pub fn enroll_from_embedding(
    path: &Path,
    name: &str,
    mut embedding: Vec<f32>,
    duration_sec: f32,
) -> Result<VoiceprintSummary, String> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err("نام پروفایل صدا نمی‌تواند خالی باشد".to_string());
    }
    if embedding.is_empty() {
        return Err("اثر انگشت صوتی معتبر نیست".to_string());
    }
    l2_normalize(&mut embedding);

    let mut list = load_all(path);
    let seq = VP_SEQ.fetch_add(1, Ordering::Relaxed);
    let vp = Voiceprint {
        id: format!("vp_{}_{}", now_millis(), seq),
        name: clean.to_string(),
        embedding,
        duration_sec: duration_sec.max(0.0),
        created_at: now_secs(),
    };
    let summary = vp.summary();
    list.push(vp);
    save_all(path, &list)?;
    Ok(summary)
}

pub fn rename_voiceprint(path: &Path, id: &str, new_name: &str) -> Result<VoiceprintSummary, String> {
    let clean = new_name.trim();
    if clean.is_empty() {
        return Err("نام جدید نمی‌تواند خالی باشد".to_string());
    }
    let mut list = load_all(path);
    let item = list
        .iter_mut()
        .find(|v| v.id == id)
        .ok_or_else(|| "پروفایل صدا پیدا نشد".to_string())?;
    item.name = clean.to_string();
    let sum = item.summary();
    save_all(path, &list)?;
    Ok(sum)
}

pub fn delete_voiceprint(path: &Path, id: &str) -> Result<(), String> {
    let mut list = load_all(path);
    let before = list.len();
    list.retain(|v| v.id != id);
    if list.len() == before {
        return Err("پروفایل صدا پیدا نشد".to_string());
    }
    save_all(path, &list)
}