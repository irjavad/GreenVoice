use std::f32::consts::PI;
use std::path::Path;
use tract_onnx::prelude::*;

pub trait SpeakerEmbedder: Send {
    fn embed(&mut self, pcm_16k: &[f32]) -> Option<Vec<f32>>;
}

/// Pure-Rust 80-bin Log-Mel Filterbank extraction (3D-Speaker CAM++ compatible)
pub fn compute_fbank_80(pcm: &[f32]) -> (usize, Vec<f32>) {
    let mut padded = if pcm.len() < 400 {
        let mut v = pcm.to_vec();
        v.resize(400, 0.0);
        v
    } else {
        pcm.to_vec()
    };

    for i in (1..padded.len()).rev() {
        padded[i] -= 0.97 * padded[i - 1];
    }

    let n_fft = 512usize;
    let n_bins = n_fft / 2 + 1;
    let n_mels = 80usize;
    let n_frames = 1 + (padded.len() - 400) / 160;

    let win: Vec<f32> = (0..400)
        .map(|i| 0.54 - 0.46 * (2.0 * PI * i as f32 / 399.0).cos())
        .collect();

    let hz_to_mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
    let mel_to_hz = |m: f32| 700.0 * ((m / 1127.0).exp() - 1.0);
    let m0 = hz_to_mel(20.0);
    let m1 = hz_to_mel(7600.0);
    let mut bins = Vec::with_capacity(n_mels + 2);
    for i in 0..=(n_mels + 1) {
        let m = m0 + (m1 - m0) * (i as f32 / (n_mels + 1) as f32);
        let b = ((n_fft as f32 + 1.0) * mel_to_hz(m) / 16000.0).floor() as usize;
        bins.push(b.min(n_bins - 1));
    }

    let mut feats = vec![0.0f32; n_frames * n_mels];
    let mut re = vec![0.0f32; n_fft];
    let mut im = vec![0.0f32; n_fft];
    let mut power = vec![0.0f32; n_bins];

    for f in 0..n_frames {
        let start = f * 160;
        re.fill(0.0);
        im.fill(0.0);
        for i in 0..400 {
            re[i] = padded[start + i] * win[i];
        }
        fft_radix2(&mut re, &mut im);
        for k in 0..n_bins {
            power[k] = re[k] * re[k] + im[k] * im[k];
        }
        let row = &mut feats[f * n_mels..(f + 1) * n_mels];
        for m in 0..n_mels {
            let (l, c, r) = (bins[m], bins[m + 1], bins[m + 2]);
            let mut sum = 0.0f32;
            if c > l {
                for k in l..c {
                    sum += power[k] * ((k - l) as f32 / (c - l) as f32);
                }
            }
            if r > c {
                for k in c..r {
                    sum += power[k] * ((r - k) as f32 / (r - c) as f32);
                }
            }
            row[m] = sum.max(1e-10).ln();
        }
    }

    for m in 0..n_mels {
        let mut mean = 0.0f32;
        for f in 0..n_frames {
            mean += feats[f * n_mels + m];
        }
        mean /= n_frames.max(1) as f32;
        for f in 0..n_frames {
            feats[f * n_mels + m] -= mean;
        }
    }

    (n_frames, feats)
}

fn fft_radix2(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let (wlen_r, wlen_i) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut wr, mut wi) = (1.0f32, 0.0f32);
            for k in 0..(len / 2) {
                let u_r = re[i + k];
                let u_i = im[i + k];
                let v_r = re[i + k + len / 2] * wr - im[i + k + len / 2] * wi;
                let v_i = re[i + k + len / 2] * wi + im[i + k + len / 2] * wr;
                re[i + k] = u_r + v_r;
                im[i + k] = u_i + v_i;
                re[i + k + len / 2] = u_r - v_r;
                im[i + k + len / 2] = u_i - v_i;
                let nwr = wr * wlen_r - wi * wlen_i;
                wi = wr * wlen_i + wi * wlen_r;
                wr = nwr;
            }
        }
        len <<= 1;
    }
}

fn acoustic_fallback(pcm: &[f32]) -> Vec<f32> {
    let (n_frames, feats) = compute_fbank_80(pcm);
    let mut emb = vec![0.0f32; 80];
    if n_frames > 0 {
        for f in 0..n_frames {
            for m in 0..80 {
                emb[m] += feats[f * 80 + m].abs();
            }
        }
    }
    let norm: f32 = emb.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-9 {
        for x in &mut emb {
            *x /= norm;
        }
    }
    emb
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

pub struct Diarizer {
    embedder: Option<Box<dyn SpeakerEmbedder>>,
    centroids: Vec<(Vec<f32>, usize)>,
    threshold: f32,
    last_speaker: Option<usize>,
}

impl Diarizer {
    pub fn new(embedder: Option<Box<dyn SpeakerEmbedder>>, threshold: f32) -> Self {
        Self {
            embedder,
            centroids: Vec::new(),
            threshold: threshold.clamp(0.30, 0.80),
            last_speaker: None,
        }
    }

    pub fn is_neural(&self) -> bool {
        self.embedder.is_some()
    }

    pub fn identify(&mut self, pcm: &[f32]) -> usize {
        if pcm.len() < 5600 {
            if let Some(prev) = self.last_speaker {
                return prev;
            }
        }
        let slice = if pcm.len() > 80_000 {
            let s = (pcm.len() - 80_000) / 2;
            &pcm[s..s + 80_000]
        } else {
            pcm
        };

        let emb = self
            .embedder
            .as_mut()
            .and_then(|e| e.embed(slice))
            .unwrap_or_else(|| acoustic_fallback(slice));

        if self.centroids.is_empty() {
            self.centroids.push((emb, 1));
            self.last_speaker = Some(1);
            return 1;
        }

        let mut best_idx = 0usize;
        let mut best_sim = -2.0f32;
        for (i, (c, _)) in self.centroids.iter().enumerate() {
            let sim = cosine(&emb, c);
            if sim > best_sim {
                best_sim = sim;
                best_idx = i;
            }
        }

        let spk = if best_sim >= self.threshold || self.centroids.len() >= 10 {
            let (c, cnt) = &mut self.centroids[best_idx];
            if best_sim >= self.threshold + 0.05 {
                let alpha = 1.0 / ((*cnt + 1).min(12) as f32);
                for (cv, ev) in c.iter_mut().zip(emb.iter()) {
                    *cv = *cv * (1.0 - alpha) + *ev * alpha;
                }
                let norm: f32 = c.iter().map(|x| x * x).sum::<f32>().sqrt();
                if norm > 1e-9 {
                    for cv in c.iter_mut() {
                        *cv /= norm;
                    }
                }
                *cnt += 1;
            }
            best_idx + 1
        } else {
            self.centroids.push((emb, 1));
            self.centroids.len()
        };

        self.last_speaker = Some(spk);
        spk
    }
}

type CampPlan = SimplePlan<TypedFact, Box<dyn TypedOp>, Graph<TypedFact, Box<dyn TypedOp>>>;

/// Pure-Rust neural speaker embedder (3D-Speaker CAM++) using tract-onnx with fixed concrete frame window
pub struct TractCampPlus {
    model: CampPlan,
    channels_last: bool,
    fixed_frames: usize,
}

impl TractCampPlus {
    fn try_build(model_path: &Path, frames: usize, channels_last: bool, optimized: bool) -> Result<Self, String> {
        let mut raw = tract_onnx::onnx()
            .model_for_path(model_path)
            .map_err(|e| format!("model_for_path: {e:?}"))?;
        let shape = if channels_last {
            tvec!(TDim::Val(1), TDim::Val(frames as i64), TDim::Val(80))
        } else {
            tvec!(TDim::Val(1), TDim::Val(80), TDim::Val(frames as i64))
        };
        raw.set_input_fact(0, InferenceFact::dt_shape(f32::datum_type(), shape))
            .map_err(|e| format!("set_input_fact: {e:?}"))?;

        let model = if optimized {
            raw.into_optimized()
                .map_err(|e| format!("into_optimized: {e:?}"))?
                .into_runnable()
                .map_err(|e| format!("into_runnable: {e:?}"))?
        } else {
            raw.into_typed()
                .map_err(|e| format!("into_typed: {e:?}"))?
                .into_runnable()
                .map_err(|e| format!("into_runnable: {e:?}"))?
        };

        // Dry-run verification to guarantee inference succeeds at runtime
        let dummy: Tensor = if channels_last {
            tract_ndarray::Array3::<f32>::zeros((1, frames, 80)).into()
        } else {
            tract_ndarray::Array3::<f32>::zeros((1, 80, frames)).into()
        };
        let outs = model
            .run(tvec!(dummy.into()))
            .map_err(|e| format!("dry_run: {e:?}"))?;
        let first = outs
            .first()
            .ok_or_else(|| "dry_run returned empty outputs".to_string())?;
        let view = first
            .to_array_view::<f32>()
            .map_err(|e| format!("dry_run output view: {e:?}"))?;
        if view.is_empty() {
            return Err("dry_run output tensor is empty".to_string());
        }

        Ok(Self {
            model,
            channels_last,
            fixed_frames: frames,
        })
    }

    pub fn load(model_path: &Path) -> Result<Self, String> {
        if !model_path.exists() {
            return Err("مدل campplus.onnx نصب نشده است".to_string());
        }
        let candidates = [
            (200usize, true, true),
            (200usize, true, false),
            (400usize, true, true),
            (200usize, false, true),
            (200usize, false, false),
        ];
        let mut errs = Vec::new();
        for &(frames, ch_last, opt) in &candidates {
            match Self::try_build(model_path, frames, ch_last, opt) {
                Ok(m) => return Ok(m),
                Err(e) => errs.push(format!("(frames={frames}, ch_last={ch_last}, opt={opt}): {e}")),
            }
        }
        Err(format!(
            "بارگذاری مدل عصبی CAM++ با tract-onnx ناموفق بود:\n{}",
            errs.join("\n")
        ))
    }

    pub fn embed_result(&mut self, pcm_16k: &[f32]) -> Result<Vec<f32>, String> {
        let (n_frames, feats) = compute_fbank_80(pcm_16k);
        if n_frames < 10 {
            return Err("صدا کوتاه‌تر از حد مجاز است".to_string());
        }

        let target = self.fixed_frames;
        let mut fixed = vec![0.0f32; target * 80];
        if n_frames >= target {
            let start_f = (n_frames - target) / 2;
            let off = start_f * 80;
            fixed.copy_from_slice(&feats[off..off + target * 80]);
        } else {
            for f in 0..target {
                let src_f = f % n_frames;
                fixed[f * 80..(f + 1) * 80].copy_from_slice(&feats[src_f * 80..(src_f + 1) * 80]);
            }
        }

        let tensor: Tensor = if self.channels_last {
            tract_ndarray::Array3::from_shape_vec((1, target, 80), fixed)
                .map_err(|e| format!("shape: {e}"))?
                .into()
        } else {
            let mut transposed = vec![0.0f32; 80 * target];
            for f in 0..target {
                for m in 0..80 {
                    transposed[m * target + f] = fixed[f * 80 + m];
                }
            }
            tract_ndarray::Array3::from_shape_vec((1, 80, target), transposed)
                .map_err(|e| format!("shape: {e}"))?
                .into()
        };

        let outputs = self
            .model
            .run(tvec!(tensor.into()))
            .map_err(|e| format!("run: {e:?}"))?;
        let first = outputs
            .first()
            .ok_or_else(|| "empty model outputs".to_string())?;
        let view = first
            .to_array_view::<f32>()
            .map_err(|e| format!("output view: {e:?}"))?;
        let mut emb: Vec<f32> = view.iter().copied().collect();
        let norm: f32 = emb.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 1e-9 {
            for v in &mut emb {
                *v /= norm;
            }
        }
        Ok(emb)
    }
}

impl SpeakerEmbedder for TractCampPlus {
    fn embed(&mut self, pcm_16k: &[f32]) -> Option<Vec<f32>> {
        self.embed_result(pcm_16k).ok()
    }
}


/// Thread-safe handle allowing ModelPool to reuse an already-optimized CAM++ ONNX graph instantly
pub struct SharedEmbedder(pub std::sync::Arc<std::sync::Mutex<TractCampPlus>>);

impl SpeakerEmbedder for SharedEmbedder {
    fn embed(&mut self, pcm_16k: &[f32]) -> Option<Vec<f32>> {
        self.0.lock().ok()?.embed(pcm_16k)
    }
}

#[cfg(test)]
mod camp_tests {
    use super::*;

    #[test]
    #[ignore]
    fn campplus_real_model_inference() {
        let p = std::env::var("CAMPPLUS_PATH")
            .unwrap_or_else(|_| "desktop/src-tauri/resources/models/campplus.onnx".to_string());
        let path = Path::new(&p);
        assert!(path.exists(), "campplus.onnx not found at {}", path.display());
        let mut embedder = TractCampPlus::load(path).expect("Failed to load CAM++ in tract-onnx");
        let pcm: Vec<f32> = (0..32000).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        let emb = embedder.embed_result(&pcm).expect("CAM++ inference failed");
        assert!(emb.len() >= 128, "Unexpected embedding dim: {}", emb.len());
        let norm: f32 = emb.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-3, "Embedding not unit-normalized: {}", norm);
        println!(
            "CAM++ pure-Rust verified! dim={}, norm={:.4}, fixed_frames={}",
            emb.len(),
            norm,
            embedder.fixed_frames
        );
    }
}