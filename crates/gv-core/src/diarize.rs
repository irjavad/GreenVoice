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

pub fn l2_normalize(v: &mut [f32]) {
    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-9 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return -1.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

pub fn acoustic_fallback(pcm: &[f32]) -> Vec<f32> {
    let (n_frames, feats) = compute_fbank_80(pcm);
    let mut emb = vec![0.0f32; 80];
    if n_frames > 0 {
        for f in 0..n_frames {
            for m in 0..80 {
                emb[m] += feats[f * 80 + m].abs();
            }
        }
    }
    l2_normalize(&mut emb);
    emb
}

pub struct Diarizer {
    embedder: Option<Box<dyn SpeakerEmbedder>>,
    centroids: Vec<(Vec<f32>, usize)>,
    threshold: f32,
    max_speakers: usize,
    last_speaker: Option<usize>,
}

impl Diarizer {
    pub fn new(embedder: Option<Box<dyn SpeakerEmbedder>>, threshold: f32) -> Self {
        Self::with_max_speakers(embedder, threshold, 10)
    }

    pub fn with_max_speakers(
        embedder: Option<Box<dyn SpeakerEmbedder>>,
        threshold: f32,
        max_speakers: usize,
    ) -> Self {
        Self {
            embedder,
            centroids: Vec::new(),
            threshold: threshold.clamp(0.30, 0.80),
            max_speakers: max_speakers.clamp(2, 20),
            last_speaker: None,
        }
    }

    pub fn is_neural(&self) -> bool {
        self.embedder.is_some()
    }

    pub fn speaker_count(&self) -> usize {
        self.centroids.len()
    }

    pub fn centroid(&self, speaker_1based: usize) -> Option<Vec<f32>> {
        if speaker_1based == 0 {
            return None;
        }
        self.centroids.get(speaker_1based - 1).map(|(c, _)| c.clone())
    }

    pub fn extract_embedding(&mut self, pcm: &[f32]) -> Vec<f32> {
        let slice = if pcm.len() > 80_000 {
            let s = (pcm.len() - 80_000) / 2;
            &pcm[s..s + 80_000]
        } else {
            pcm
        };
        self.embedder
            .as_mut()
            .and_then(|e| e.embed(slice))
            .unwrap_or_else(|| acoustic_fallback(slice))
    }

    pub fn identify(&mut self, pcm: &[f32]) -> usize {
        self.identify_with_emb(pcm).0
    }

    /// Online speaker identification that also returns the utterance embedding for 2-pass offline clustering
    pub fn identify_with_emb(&mut self, pcm: &[f32]) -> (usize, Option<Vec<f32>>) {
        if pcm.len() < 5600 {
            if let Some(prev) = self.last_speaker {
                return (prev, None);
            }
        }
        let emb = self.extract_embedding(pcm);

        if self.centroids.is_empty() {
            self.centroids.push((emb.clone(), 1));
            self.last_speaker = Some(1);
            return (1, Some(emb));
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

        let spk = if best_sim >= self.threshold || self.centroids.len() >= self.max_speakers {
            let (c, cnt) = &mut self.centroids[best_idx];
            if best_sim >= self.threshold + 0.05 {
                let alpha = 1.0 / ((*cnt + 1).min(12) as f32);
                for (cv, ev) in c.iter_mut().zip(emb.iter()) {
                    *cv = *cv * (1.0 - alpha) + *ev * alpha;
                }
                l2_normalize(c);
                *cnt += 1;
            }
            best_idx + 1
        } else {
            self.centroids.push((emb.clone(), 1));
            self.centroids.len()
        };

        self.last_speaker = Some(spk);
        (spk, Some(emb))
    }
}

/// 1-to-1 Voiceprint / Speaker Lock filter with grace window for short continuation words
pub struct SpeakerLock {
    target_emb: Vec<f32>,
    threshold: f32,
    grace_secs: f32,
    last_match_end: Option<f32>,
}

impl SpeakerLock {
    pub fn new(mut target_emb: Vec<f32>, threshold: f32) -> Self {
        l2_normalize(&mut target_emb);
        Self {
            target_emb,
            threshold: threshold.clamp(0.30, 0.80),
            grace_secs: 1.6,
            last_match_end: None,
        }
    }

    pub fn check(&mut self, emb: &[f32], seg_start: f32, seg_end: f32, pcm_len: usize) -> (bool, f32) {
        let within_grace = self
            .last_match_end
            .map(|prev_end| (seg_start - prev_end) <= self.grace_secs)
            .unwrap_or(false);

        // Very short utterance (< 0.4s like "بله" / "آره"): rely on continuation grace window
        if pcm_len < 6400 {
            if within_grace {
                self.last_match_end = Some(seg_end.max(self.last_match_end.unwrap_or(seg_end)));
                return (true, 1.0);
            }
        }

        let sim = cosine(emb, &self.target_emb);
        let eff_thresh = if within_grace && pcm_len < 16_000 {
            (self.threshold - 0.06).max(0.28)
        } else {
            self.threshold
        };

        if sim >= eff_thresh {
            self.last_match_end = Some(seg_end);
            (true, sim)
        } else {
            (false, sim)
        }
    }
}

/// High-accuracy 2-Pass Offline Agglomerative Hierarchical Clustering (up to 20 speakers).
/// Handles long 5+ hour files fast via proto-clustering when utterances > 350.
pub fn cluster_embeddings_offline(
    embeddings: &[Option<Vec<f32>>],
    threshold: f32,
    max_speakers: usize,
) -> Vec<usize> {
    let n = embeddings.len();
    if n == 0 {
        return Vec::new();
    }
    let eff_thresh = threshold.clamp(0.30, 0.80);
    let max_spk = max_speakers.clamp(2, 20);

    let mut valid: Vec<(usize, &Vec<f32>)> = Vec::new();
    for (i, opt) in embeddings.iter().enumerate() {
        if let Some(e) = opt {
            if !e.is_empty() {
                valid.push((i, e));
            }
        }
    }
    if valid.is_empty() {
        return vec![1; n];
    }

    struct Cluster {
        members: Vec<usize>,
        sum: Vec<f32>,
        centroid: Vec<f32>,
    }

    let mut clusters: Vec<Cluster> = Vec::new();
    if valid.len() > 350 {
        // Fast high-precision proto-merge to keep exact AHC under ~15ms even for 5-hour files
        let pre_thresh = (eff_thresh + 0.18).min(0.84);
        for (orig_i, emb) in valid {
            let mut best: Option<(usize, f32)> = None;
            for (ci, c) in clusters.iter().enumerate() {
                let s = cosine(emb, &c.centroid);
                if s >= pre_thresh && best.map(|(_, bs)| s > bs).unwrap_or(true) {
                    best = Some((ci, s));
                }
            }
            if let Some((ci, _)) = best {
                let c = &mut clusters[ci];
                c.members.push(orig_i);
                for (sv, ev) in c.sum.iter_mut().zip(emb.iter()) {
                    *sv += *ev;
                }
                c.centroid.copy_from_slice(&c.sum);
                l2_normalize(&mut c.centroid);
            } else {
                let mut cent = emb.clone();
                l2_normalize(&mut cent);
                clusters.push(Cluster {
                    members: vec![orig_i],
                    sum: emb.clone(),
                    centroid: cent,
                });
            }
        }
    } else {
        for (orig_i, emb) in valid {
            let mut cent = emb.clone();
            l2_normalize(&mut cent);
            clusters.push(Cluster {
                members: vec![orig_i],
                sum: emb.clone(),
                centroid: cent,
            });
        }
    }

    // Exact Centroid/Average-Linkage Agglomerative Hierarchical Clustering
    while clusters.len() > 1 {
        let mut best_i = 0usize;
        let mut best_j = 1usize;
        let mut best_sim = -2.0f32;
        for i in 0..clusters.len() {
            for j in (i + 1)..clusters.len() {
                let s = cosine(&clusters[i].centroid, &clusters[j].centroid);
                if s > best_sim {
                    best_sim = s;
                    best_i = i;
                    best_j = j;
                }
            }
        }

        if clusters.len() <= max_spk && best_sim < eff_thresh {
            break;
        }

        let merged = clusters.swap_remove(best_j);
        let dst = &mut clusters[best_i];
        dst.members.extend(merged.members);
        for (sv, mv) in dst.sum.iter_mut().zip(merged.sum.iter()) {
            *sv += *mv;
        }
        dst.centroid.copy_from_slice(&dst.sum);
        l2_normalize(&mut dst.centroid);
    }

    // Order speaker IDs strictly by first appearance (1, 2, 3, ...)
    clusters.sort_by_key(|c| c.members.iter().copied().min().unwrap_or(usize::MAX));

    let mut labels = vec![0usize; n];
    for (ci, c) in clusters.iter().enumerate() {
        let spk = ci + 1;
        for &orig_i in &c.members {
            labels[orig_i] = spk;
        }
    }

    // Fill any short unembedded segments from nearest neighbor
    let mut last_valid = 0usize;
    for lbl in &mut labels {
        if *lbl != 0 {
            last_valid = *lbl;
        } else if last_valid != 0 {
            *lbl = last_valid;
        }
    }
    let first_nonzero = labels.iter().copied().find(|&x| x != 0).unwrap_or(1);
    for lbl in &mut labels {
        if *lbl == 0 {
            *lbl = first_nonzero;
        }
    }
    labels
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
        l2_normalize(&mut emb);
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
    fn offline_clustering_and_speaker_lock_work() {
        let mut a1 = vec![1.0, 0.05, 0.0, 0.0];
        let mut a2 = vec![0.98, 0.12, 0.0, 0.0];
        let mut b1 = vec![0.0, 1.0, 0.05, 0.0];
        let mut c1 = vec![0.0, 0.0, 1.0, 0.05];
        l2_normalize(&mut a1);
        l2_normalize(&mut a2);
        l2_normalize(&mut b1);
        l2_normalize(&mut c1);

        let embs = vec![Some(a1.clone()), None, Some(b1.clone()), Some(a2.clone()), Some(c1)];
        let labels = cluster_embeddings_offline(&embs, 0.55, 10);
        assert_eq!(labels, vec![1, 1, 2, 1, 3]);

        let mut lock = SpeakerLock::new(a1, 0.50);
        assert!(lock.check(&a2, 0.0, 2.0, 32000).0);
        // Short filler word within 1.6s grace window passes
        assert!(lock.check(&b1, 2.8, 3.0, 3200).0);
        // Different speaker with full utterance is rejected
        assert!(!lock.check(&b1, 3.2, 5.0, 28800).0);
    }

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