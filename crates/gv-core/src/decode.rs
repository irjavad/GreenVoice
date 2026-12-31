use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub struct Resampler {
    in_rate: f64,
    channels: usize,
    pos: f64,
    prev: f32,
    has_prev: bool,
}

impl Resampler {
    pub fn new(in_rate: u32, channels: u16) -> Self {
        Self {
            in_rate: in_rate.max(8000) as f64,
            channels: channels.max(1) as usize,
            pos: 0.0,
            prev: 0.0,
            has_prev: false,
        }
    }

    pub fn process(&mut self, interleaved: &[f32], out: &mut Vec<f32>) {
        if interleaved.is_empty() {
            return;
        }
        let frames = interleaved.len() / self.channels;
        if frames == 0 {
            return;
        }
        let mut mono = Vec::with_capacity(frames);
        if self.channels == 1 {
            mono.extend_from_slice(&interleaved[..frames]);
        } else {
            let inv = 1.0 / (self.channels as f32);
            for ch in interleaved.chunks_exact(self.channels) {
                let sum: f32 = ch.iter().sum();
                mono.push(sum * inv);
            }
        }
        if (self.in_rate - 16_000.0).abs() < 1.0 {
            out.extend_from_slice(&mono);
            self.prev = *mono.last().unwrap();
            self.has_prev = true;
            return;
        }
        let step = self.in_rate / 16_000.0;
        let n = mono.len() as f64;
        if !self.has_prev {
            self.prev = mono[0];
            self.has_prev = true;
        }
        while self.pos < (n - 1.0) {
            let idx = self.pos.floor() as isize;
            let frac = (self.pos - idx as f64) as f32;
            let s0 = if idx < 0 { self.prev } else { mono[idx as usize] };
            let s1 = if idx + 1 < 0 { self.prev } else { mono[(idx + 1) as usize] };
            out.push(s0 + (s1 - s0) * frac);
            self.pos += step;
        }
        self.pos -= n;
        self.prev = mono[mono.len() - 1];
    }
}

/// Probe audio/video duration with Symphonia (uses time_base first, then sample_rate)
pub fn probe_duration_native(path: &Path) -> Option<f64> {
    let file = File::open(path).ok()?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .ok()?;
    let track = probed
        .format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())?;

    let params = &track.codec_params;
    if let (Some(n_frames), Some(tb)) = (params.n_frames, params.time_base) {
        if n_frames > 0 {
            let t = tb.calc_time(n_frames);
            let sec = t.seconds as f64 + t.frac;
            if sec > 0.05 {
                return Some(sec);
            }
        }
    }
    if let (Some(sr), Some(frames)) = (params.sample_rate, params.n_frames) {
        if sr > 0 && frames > 0 {
            let sec = frames as f64 / sr as f64;
            if sec > 0.05 {
                return Some(sec);
            }
        }
    }
    None
}

/// Parse `Duration: HH:MM:SS.xx` from `ffmpeg -i <file>` stderr output for accurate progress bars
pub fn parse_ffmpeg_duration(stderr: &str) -> Option<f64> {
    let marker = "Duration:";
    let idx = stderr.find(marker)?;
    let rest = stderr[idx + marker.len()..].trim_start();
    let token = rest.split([',', ' ', '\r', '\n']).next()?.trim();
    if token.eq_ignore_ascii_case("N/A") || token.is_empty() {
        return None;
    }
    let mut parts = token.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    let total = h * 3600.0 + m * 60.0 + s;
    if total.is_finite() && total > 0.05 {
        Some(total)
    } else {
        None
    }
}

/// Stream audio or MP4/MKV audio track as 16kHz mono chunks with constant RAM (no FFmpeg)
pub fn stream_audio_native<F>(path: &Path, cancel: &AtomicBool, mut on_chunk: F) -> Result<(), String>
where
    F: FnMut(&[f32]),
{
    let file = File::open(path).map_err(|e| format!("باز کردن فایل ممکن نشد: {e}"))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
        .map_err(|e| format!("فرمت فایل با دیکدر داخلی پشتیبانی نشد: {e}"))?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
        .ok_or("تراک صوتی در فایل پیدا نشد")?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("کدک صوتی پشتیبانی نشد: {e}"))?;

    let mut resampler: Option<Resampler> = None;
    let mut out_buf: Vec<f32> = Vec::with_capacity(16_384);

    loop {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymphError::ResetRequired) => break,
            Err(_) => continue,
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let ch = spec.channels.count() as u16;
                let res = resampler.get_or_insert_with(|| Resampler::new(spec.rate, ch));
                let mut sbuf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                sbuf.copy_interleaved_ref(decoded);
                out_buf.clear();
                res.process(sbuf.samples(), &mut out_buf);
                if !out_buf.is_empty() {
                    on_chunk(&out_buf);
                }
            }
            Err(SymphError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    Ok(())
}