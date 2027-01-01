use std::f32::consts::PI;
use std::path::Path;
use tract_onnx::prelude::*;

pub trait SpeakerEmbedder: Send {
    fn embed(&mut self, pcm_16k: &[f32]) -> Option<Vec<f32>>;
}

fn hz_to_mel_kaldi(f: f32) -> f32 {
    1127.0 * (1.0 + f / 700.0).ln()
}

/// Build continuous Kaldi triangular Mel filterbank (20 Hz .. 8000 Hz, 80 bins, 512 FFT)
/// Every single one of the 80 channels has non-zero smooth triangular weights.
fn build_kaldi_mel_filters(n_fft: usize, n_mels: usize, sample_rate: f32) -> Vec<Vec<(usize, f32)>> {
    let n_bins = n_fft / 2 + 1;
    let m_low = hz_to_mel_kaldi(20.0);
    let m_high = hz_to_mel_kaldi(sample_rate * 0.5);
    let mel_step = (m_high - m_low) / (n_mels as f32 + 1.0);

    let bin_mels: Vec<f32> = (0..n_bins)
        .map(|k| hz_to_mel_kaldi(k as f32 * sample_rate / n_fft as f32))
        .collect();

    let mut filters = Vec::with_capacity(n_mels);
    for m in 0..n_mels {
        let left = m_low + m as f32 * mel_step;
        let center = m_low + (m as f32 + 1.0) * mel_step;
        let right = m_low + (m as f32 + 2.0) * mel_step;
        let mut taps = Vec::new();
        for (k, &mk) in bin_mels.iter().enumerate() {
            let up = (mk - left) / (center - left);
            let down = (right - mk) / (right - center);
            let w = up.min(down).max(0.0);
            if w > 0.0 {
                taps.push((k, w));
            }
        }
        filters.push(taps);
    }
    filters
}

/// Core Kaldi-compatible 80-bin Log-Mel Filterbank extraction (returns raw log-mel frames + frame log energies)
fn compute_fbank_kaldi_raw(pcm: &[f32]) -> (usize, Vec<f32>, Vec<f32>) {
    let n_fft = 512usize;
    let n_bins = n_fft / 2 + 1;
    let n_mels = 80usize;
    let win_len = 400usize;
    let hop = 160usize;

    let mut padded = if pcm.len() < win_len {
        let mut v = pcm.to_vec();
        v.resize(win_len, 0.0);
        v
    } else {
        pcm.to_vec()
    };

    // Scale normalized [-1, 1] audio to Kaldi 16-bit PCM scale [-32768, 32768]
    // so quiet bins never clip to artificial log-floor values.
    let peak = padded.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    if peak <= 2.0 {
        for s in &mut padded {
            *s *= 32768.0;
        }
    }

    let n_frames = 1 + (padded.len() - win_len) / hop;

    // Povey window: Kaldi / 3D-Speaker CAM++ default
    let win: Vec<f32> = (0..win_len)
        .map(|i| {
            let hann = 0.5 - 0.5 * (2.0 * PI * i as f32 / (win_len as f32 - 1.0)).cos();
            hann.max(0.0).powf(0.85)
        })
        .collect();

    let filters = build_kaldi_mel_filters(n_fft, n_mels, 16000.0);

    let mut feats = vec![0.0f32; n_frames * n_mels];
    let mut energies = vec![0.0f32; n_frames];
    let mut frame = vec![0.0f32; win_len];
    let mut re = vec![0.0f32; n_fft];
    let mut im = vec![0.0f32; n_fft];
    let mut power = vec![0.0f32; n_bins];

    for f in 0..n_frames {
        let start = f * hop;
        frame.copy_from_slice(&padded[start..start + win_len]);

        // 1. Per-frame DC offset removal (Kaldi remove_dc_offset = true)
        let mean = frame.iter().sum::<f32>() / win_len as f32;
        for x in &mut frame {
            *x -= mean;
        }

        // 2. Per-frame Kaldi pre-emphasis (0.97)
        for i in (1..win_len).rev() {
            frame[i] -= 0.97 * frame[i - 1];
        }
        frame[0] *= 0.03;

        // 3. Windowing & 512-point FFT
        re.fill(0.0);
        im.fill(0.0);
        for i in 0..win_len {
            re[i] = frame[i] * win[i];
        }
        fft_radix2(&mut re, &mut im);

        let mut total_e = 0.0f32;
        for k in 0..n_bins {
            let p = re[k] * re[k] + im[k] * im[k];
            power[k] = p;
            total_e += p;
        }
        energies[f] = total_e.max(f32::EPSILON).ln();

        // 4. Continuous Kaldi Mel filterbank
        let row = &mut feats[f * n_mels..(f + 1) * n_mels];
        for (m, taps) in filters.iter().enumerate() {
            let mut sum = 0.0f32;
            for &(k, w) in taps {
                sum += power[k] * w;
            }
            row[m] = sum.max(f32::EPSILON).ln();
        }
    }

    (n_frames, feats, energies)
}

/// Pure-Rust Kaldi-compatible 80-bin Log-Mel Filterbank with CMN (3D-Speaker CAM++ exact match)
pub fn compute_fbank_80(pcm: &[f32]) -> (usize, Vec<f32>) {
    let (n_frames, mut feats, _) = compute_fbank_kaldi_raw(pcm);
    let n_mels = 80usize;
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

/// Active-speech-only Kaldi 80-dim Fbank with VAD-aware CMN (strips silent frames so pauses don't skew CMN)
fn compute_fbank_active(pcm: &[f32]) -> (usize, Vec<f32>) {
    let (n_frames, feats, energies) = compute_fbank_kaldi_raw(pcm);
    let n_mels = 80usize;
    if n_frames == 0 {
        return (0, Vec::new());
    }

    let mut sorted_e = energies.clone();
    sorted_e.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p90 = sorted_e[(sorted_e.len() * 9 / 10).min(sorted_e.len() - 1)];
    let e_floor = p90 - 5.5; // ~24 dB below active speech peak

    let active_idx: Vec<usize> = energies
        .iter()
        .enumerate()
        .filter_map(|(i, &e)| if e >= e_floor { Some(i) } else { None })
        .collect();

    let use_active = active_idx.len() >= 15 && active_idx.len() * 3 >= n_frames;
    let mut out = if use_active {
        let mut v = Vec::with_capacity(active_idx.len() * n_mels);
        for &fi in &active_idx {
            v.extend_from_slice(&feats[fi * n_mels..(fi + 1) * n_mels]);
        }
        v
    } else {
        feats
    };
    let out_frames = out.len() / n_mels;

    for m in 0..n_mels {
        let mut mean = 0.0f32;
        for f in 0..out_frames {
            mean += out[f * n_mels + m];
        }
        mean /= out_frames.max(1) as f32;
        for f in 0..out_frames {
            out[f * n_mels + m] -= mean;
        }
    }

    (out_frames, out)
}

fn reflect_index(idx: usize, len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let period = 2 * (len - 1);
    let r = idx % period;
    if r < len { r } else { period - r }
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
            threshold: threshold.clamp(0.25, 0.80),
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

    /// Return all OTHER speakers' centroids for competitive impostor contrast in SpeakerLock
    pub fn other_centroids(&self, speaker_1based: usize) -> Vec<Vec<f32>> {
        self.centroids
            .iter()
            .enumerate()
            .filter_map(|(i, (c, _))| {
                if i + 1 != speaker_1based {
                    Some(c.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    /// Extract speaker embedding cleanly — NEVER mixes 80-dim fallback vectors into 192-dim CAM++ space!
    pub fn extract_embedding(&mut self, pcm: &[f32]) -> Option<Vec<f32>> {
        if pcm.len() < 4800 {
            return None;
        }
        let slice = if pcm.len() > 96_000 {
            let s = (pcm.len() - 96_000) / 2;
            &pcm[s..s + 96_000]
        } else {
            pcm
        };
        if let Some(ref mut e) = self.embedder {
            e.embed(slice)
        } else {
            Some(acoustic_fallback(slice))
        }
    }

    pub fn identify(&mut self, pcm: &[f32]) -> usize {
        self.identify_with_emb(pcm).0
    }

    /// Online speaker identification with hysteresis and minimum duration guard against phantom speakers
    pub fn identify_with_emb(&mut self, pcm: &[f32]) -> (usize, Option<Vec<f32>>) {
        // Very short segment (< 0.4s): keep previous speaker without polluting centroids
        if pcm.len() < 6400 {
            if let Some(prev) = self.last_speaker {
                return (prev, None);
            }
        }
        let emb = match self.extract_embedding(pcm) {
            Some(e) => e,
            None => return (self.last_speaker.unwrap_or(1), None),
        };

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

        // Hysteresis: slightly favor staying on the current speaker to prevent 1-word flicker
        if let Some(prev) = self.last_speaker {
            let prev_idx = prev - 1;
            if prev_idx < self.centroids.len() && prev_idx != best_idx {
                let prev_sim = cosine(&emb, &self.centroids[prev_idx].0);
                if prev_sim >= self.threshold - 0.03 && (best_sim - prev_sim) < 0.05 {
                    best_idx = prev_idx;
                    best_sim = prev_sim;
                }
            }
        }

        // Require at least 0.9s of real speech to spawn a NEW speaker (eliminates phantom Speaker 3/4!)
        let can_spawn_new = pcm.len() >= 14_400 && self.centroids.len() < self.max_speakers;

        let spk = if best_sim >= self.threshold || !can_spawn_new {
            // Only update centroid on high-confidence matches from decent-length segments
            if best_sim >= self.threshold + 0.08 && pcm.len() >= 12_800 {
                let (c, cnt) = &mut self.centroids[best_idx];
                let alpha = 1.0 / ((*cnt + 1).min(16) as f32);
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

/// 1-to-1 Voiceprint / Speaker Lock filter with competitive impostor rejection and safe non-chaining grace window
pub struct SpeakerLock {
    target_emb: Vec<f32>,
    impostors: Vec<Vec<f32>>,
    threshold: f32,
    grace_secs: f32,
    last_match_end: Option<f32>,
}

impl SpeakerLock {
    pub fn new(target_emb: Vec<f32>, threshold: f32) -> Self {
        Self::with_impostors(target_emb, Vec::new(), threshold)
    }

    pub fn with_impostors(mut target_emb: Vec<f32>, mut impostors: Vec<Vec<f32>>, threshold: f32) -> Self {
        l2_normalize(&mut target_emb);
        for imp in &mut impostors {
            l2_normalize(imp);
        }
        Self {
            target_emb,
            impostors,
            threshold: threshold.clamp(0.25, 0.80),
            grace_secs: 0.9,
            last_match_end: None,
        }
    }

    /// Check whether an utterance matches the locked speaker.
    /// IMPORTANT: Grace passes NEVER extend `last_match_end`, preventing chain-acceptance of other speakers!
    pub fn check(&mut self, emb: Option<&[f32]>, seg_start: f32, seg_end: f32, pcm_len: usize) -> (bool, f32) {
        let within_grace = self
            .last_match_end
            .map(|prev_end| (seg_start - prev_end) <= self.grace_secs && seg_start >= prev_end - 0.5)
            .unwrap_or(false);

        let e = match emb {
            Some(v) if v.len() == self.target_emb.len() => v,
            _ => {
                // Unembeddable tiny filler word (< 0.4s): allow ONLY within 0.9s of a REAL match,
                // and DO NOT update last_match_end!
                if within_grace && pcm_len < 6400 {
                    return (true, 0.0);
                }
                return (false, -1.0);
            }
        };

        let sim_target = cosine(e, &self.target_emb);

        // If other speakers/voiceprints are known, reject immediately if another voice is closer!
        if !self.impostors.is_empty() {
            let best_imp = self
                .impostors
                .iter()
                .map(|imp| cosine(e, imp))
                .fold(-2.0f32, f32::max);
            if best_imp > sim_target - 0.02 {
                return (false, sim_target);
            }
        }

        if sim_target >= self.threshold {
            self.last_match_end = Some(seg_end);
            (true, sim_target)
        } else if within_grace && pcm_len < 12_800 && sim_target >= (self.threshold - 0.04).max(0.24) {
            // Short continuation word right after locked speaker: allow WITHOUT extending last_match_end
            (true, sim_target)
        } else {
            (false, sim_target)
        }
    }
}

/// High-accuracy 2-Pass Offline Agglomerative Hierarchical Clustering (up to 20 speakers) + Median Smoothing
pub fn cluster_embeddings_offline(
    embeddings: &[Option<Vec<f32>>],
    threshold: f32,
    max_speakers: usize,
) -> Vec<usize> {
    let n = embeddings.len();
    if n == 0 {
        return Vec::new();
    }
    let eff_thresh = threshold.clamp(0.25, 0.80);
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

    clusters.sort_by_key(|c| c.members.iter().copied().min().unwrap_or(usize::MAX));

    let mut labels = vec![0usize; n];
    for (ci, c) in clusters.iter().enumerate() {
        let spk = ci + 1;
        for &orig_i in &c.members {
            labels[orig_i] = spk;
        }
    }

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

    // 1-segment spike smoothing: A - B - A (where B is an isolated single short glitch) -> A - A - A
    if labels.len() >= 3 {
        let snap = labels.clone();
        for i in 1..(labels.len() - 1) {
            if snap[i - 1] == snap[i + 1] && snap[i] != snap[i - 1] {
                if embeddings[i].is_none() {
                    labels[i] = snap[i - 1];
                }
            }
        }
    }

    labels
}

type CampPlan = SimplePlan<TypedFact, Box<dyn TypedOp>, Graph<TypedFact, Box<dyn TypedOp>>>;

/// Pure-Rust neural speaker embedder (3D-Speaker CAM++) using tract-onnx with exact Kaldi fbank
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

    fn run_window(&mut self, fixed: Vec<f32>) -> Result<Vec<f32>, String> {
        let target = self.fixed_frames;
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

    pub fn embed_result(&mut self, pcm_16k: &[f32]) -> Result<Vec<f32>, String> {
        let (n_frames, feats) = compute_fbank_active(pcm_16k);
        if n_frames < 20 {
            return Err("صدا کوتاه‌تر از حد مجاز است".to_string());
        }

        let target = self.fixed_frames;
        if n_frames <= target {
            // Smooth mirror/reflect padding avoids harsh wrap-around discontinuities
            let mut fixed = vec![0.0f32; target * 80];
            for f in 0..target {
                let src_f = reflect_index(f, n_frames);
                fixed[f * 80..(f + 1) * 80].copy_from_slice(&feats[src_f * 80..(src_f + 1) * 80]);
            }
            return self.run_window(fixed);
        }

        // Long segment: average up to 3 overlapping windows for rock-solid speaker embeddings
        let span = n_frames - target;
        let starts: Vec<usize> = if span >= target / 2 {
            vec![0, span / 2, span]
        } else if span >= 20 {
            vec![0, span]
        } else {
            vec![span / 2]
        };

        let mut acc: Vec<f32> = Vec::new();
        for s in starts {
            let off = s * 80;
            let win = feats[off..off + target * 80].to_vec();
            let emb = self.run_window(win)?;
            if acc.is_empty() {
                acc = emb;
            } else {
                for (a, b) in acc.iter_mut().zip(emb.iter()) {
                    *a += *b;
                }
            }
        }
        l2_normalize(&mut acc);
        Ok(acc)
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
    fn kaldi_mel_filterbank_has_zero_dead_bins() {
        let filters = build_kaldi_mel_filters(512, 80, 16000.0);
        assert_eq!(filters.len(), 80);
        for (m, taps) in filters.iter().enumerate() {
            let sum: f32 = taps.iter().map(|(_, w)| *w).sum();
            assert!(sum > 0.5, "Mel channel {m} has weak/zero weight sum: {sum}");
        }
    }

    #[test]
    fn offline_clustering_and_impostor_speaker_lock_work() {
        let mut a1 = vec![1.0, 0.05, 0.0, 0.0];
        let mut a2 = vec![0.98, 0.12, 0.0, 0.0];
        let mut b1 = vec![0.0, 1.0, 0.05, 0.0];
        let mut c1 = vec![0.0, 0.0, 1.0, 0.05];
        l2_normalize(&mut a1);
        l2_normalize(&mut a2);
        l2_normalize(&mut b1);
        l2_normalize(&mut c1);

        let embs = vec![Some(a1.clone()), None, Some(b1.clone()), Some(a2.clone()), Some(c1)];
        let labels = cluster_embeddings_offline(&embs, 0.45, 10);
        assert_eq!(labels, vec![1, 1, 2, 1, 3]);

        // Competitive impostor lock: Speaker B is rejected even if threshold is low,
        // and short grace passes NEVER chain-extend last_match_end!
        let mut lock = SpeakerLock::with_impostors(a1.clone(), vec![b1.clone()], 0.42);
        assert!(lock.check(Some(&a2), 0.0, 2.0, 32000).0);
        // Unembeddable filler at t=2.5 (within 0.9s of 2.0) passes WITHOUT extending last_match_end
        assert!(lock.check(None, 2.5, 2.8, 3200).0);
        // Next unembeddable filler at t=3.1 (1.1s after real match 2.0) is REJECTED (no chaining!)
        assert!(!lock.check(None, 3.1, 3.4, 3200).0);
        // Impostor B is rejected immediately
        assert!(!lock.check(Some(&b1), 2.1, 3.5, 22400).0);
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
