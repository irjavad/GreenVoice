use flate2::read::GzDecoder;
use serde::Serialize;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Clone, Debug, Serialize)]
pub struct ModelSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub filename: &'static str,
    pub url: &'static str,
    pub gzipped: bool,
    pub approx_mb: f32,
    pub required: bool,
    pub category: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct ModelStatus {
    pub spec: ModelSpec,
    pub installed: bool,
    pub bundled: bool,
    pub size_mb: f64,
}

pub const CATALOG: &[ModelSpec] = &[
    ModelSpec {
        id: "vad",
        title: "Silero VAD (تشخیص گفتار و سکوت)",
        filename: "silero_vad.onnx",
        url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/silero_vad.onnx.gz",
        gzipped: true,
        approx_mb: 1.9,
        required: true,
        category: "core",
    },
    ModelSpec {
        id: "para",
        title: "TinyPar (پاراگراف‌بندی خودکار)",
        filename: "tinypar.tpar",
        url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/tinypar.tpar.gz",
        gzipped: true,
        approx_mb: 0.7,
        required: false,
        category: "core",
    },
    ModelSpec {
        id: "lid",
        title: "TinyLID (تشخیص خودکار زبان)",
        filename: "tinylid.bin",
        url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/tinylid.bin.gz",
        gzipped: true,
        approx_mb: 3.7,
        required: false,
        category: "core",
    },
    ModelSpec {
        id: "fa",
        title: "فارسی دقیق (Persian)",
        filename: "fa.tzf",
        url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/fa.tzf.gz",
        gzipped: true,
        approx_mb: 34.2,
        required: false,
        category: "lang",
    },
    ModelSpec {
        id: "en-fa",
        title: "دوزبانه فارسی + انگلیسی",
        filename: "en-fa.tzf",
        url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-fa.tzf.gz",
        gzipped: true,
        approx_mb: 28.7,
        required: false,
        category: "lang",
    },
    ModelSpec {
        id: "en",
        title: "انگلیسی دقیق (English)",
        filename: "en-ru-uk.tzf",
        url: "https://huggingface.co/TelegramMessenger/TinyASR/resolve/main/models/en-ru-uk.tzf.gz",
        gzipped: true,
        approx_mb: 31.9,
        required: false,
        category: "lang",
    },
    ModelSpec {
        id: "campplus",
        title: "تشخیص گوینده (3D-Speaker CAM++)",
        filename: "campplus.onnx",
        url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx",
        gzipped: false,
        approx_mb: 27.0,
        required: false,
        category: "diarize",
    },
];

pub fn find_spec(id: &str) -> Option<&'static ModelSpec> {
    CATALOG.iter().find(|m| m.id == id)
}

pub fn resolve_model_path(user_dir: &Path, bundled_dir: Option<&Path>, filename: &str) -> Option<PathBuf> {
    let up = user_dir.join(filename);
    if fs::metadata(&up).is_ok_and(|m| m.len() > 10_000) {
        return Some(up);
    }
    if let Some(bd) = bundled_dir {
        let bp = bd.join(filename);
        if fs::metadata(&bp).is_ok_and(|m| m.len() > 10_000) {
            return Some(bp);
        }
    }
    None
}

pub fn list_status(models_dir: &Path) -> Vec<ModelStatus> {
    list_status_with_bundled(models_dir, None)
}

pub fn list_status_with_bundled(user_dir: &Path, bundled_dir: Option<&Path>) -> Vec<ModelStatus> {
    CATALOG
        .iter()
        .map(|spec| {
            let up = user_dir.join(spec.filename);
            let u_meta = fs::metadata(&up).ok().filter(|m| m.len() > 10_000);
            let b_meta = bundled_dir
                .and_then(|bd| fs::metadata(bd.join(spec.filename)).ok())
                .filter(|m| m.len() > 10_000);

            let (installed, bundled, size_bytes) = if let Some(m) = u_meta {
                (true, false, m.len())
            } else if let Some(m) = b_meta {
                (true, true, m.len())
            } else {
                (false, false, 0)
            };

            let size_mb = (size_bytes as f64 / (1024.0 * 1024.0) * 100.0).round() / 100.0;
            ModelStatus {
                spec: spec.clone(),
                installed,
                bundled,
                size_mb,
            }
        })
        .collect()
}

pub fn download_model<F>(models_dir: &Path, id: &str, mut on_progress: F) -> Result<(), String>
where
    F: FnMut(u64, u64),
{
    let spec = find_spec(id).ok_or_else(|| format!("مدل ناشناخته: {id}"))?;
    fs::create_dir_all(models_dir).map_err(|e| e.to_string())?;

    let total = (spec.approx_mb * 1024.0 * 1024.0) as u64;
    on_progress(0, total);

    let tmp_dl = models_dir.join(format!("{}.download", spec.filename));
    let final_path = models_dir.join(spec.filename);

    let mut cmd = Command::new("curl");
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let status = cmd
        .args(["-sS", "-L", "--fail", spec.url, "-o"])
        .arg(&tmp_dl)
        .status()
        .map_err(|e| format!("اجرای curl برای دانلود {} ناموفق بود: {e}", spec.title))?;

    if !status.success() {
        let _ = fs::remove_file(&tmp_dl);
        return Err(format!("دانلود {} ناموفق بود (کد خطا: {:?})", spec.title, status.code()));
    }

    on_progress(total, total);

    if spec.gzipped {
        let tmp_raw = models_dir.join(format!("{}.raw", spec.filename));
        let in_f = File::open(&tmp_dl).map_err(|e| e.to_string())?;
        let mut dec = GzDecoder::new(in_f);
        let mut out_f = File::create(&tmp_raw).map_err(|e| e.to_string())?;
        io::copy(&mut dec, &mut out_f).map_err(|e| format!("خطا در استخراج فایل فشرده: {e}"))?;
        let _ = fs::remove_file(&tmp_dl);
        let _ = fs::remove_file(&final_path);
        fs::rename(&tmp_raw, &final_path).map_err(|e| e.to_string())?;
    } else {
        let _ = fs::remove_file(&final_path);
        fs::rename(&tmp_dl, &final_path).map_err(|e| e.to_string())?;
    }

    Ok(())
}