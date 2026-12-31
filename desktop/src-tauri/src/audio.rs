use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use gv_core::decode::Resampler;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub enum CaptureHandle {
    Cpal(cpal::Stream),
    #[cfg(target_os = "macos")]
    MacSysAudio {
        stop: Arc<AtomicBool>,
        child: Arc<Mutex<Option<std::process::Child>>>,
    },
}

#[cfg(target_os = "macos")]
impl Drop for CaptureHandle {
    fn drop(&mut self) {
        if let CaptureHandle::MacSysAudio { stop, child } = self {
            stop.store(true, Ordering::Relaxed);
            if let Ok(mut g) = child.lock() {
                if let Some(mut ch) = g.take() {
                    let _ = ch.kill();
                    let _ = ch.wait();
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn open_macos_system_audio(
    helper_bin: Option<&Path>,
    buf: Arc<Mutex<VecDeque<f32>>>,
    level: Arc<AtomicU32>,
) -> Result<CaptureHandle, String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::thread;

    let bin = helper_bin.filter(|p| p.exists()).ok_or(
        "ابزار شنود صدای سیستم macOS پیدا نشد؛ مطمئن شوید نسخه کامل macOS را نصب کرده‌اید.",
    )?;

    let mut child = Command::new(bin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("اجرای شنود صدای سیستم macOS ناموفق بود (دسترسی Screen & System Audio Recording را در System Settings بررسی کنید): {e}"))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or("عدم دسترسی به جریان خروجی صدای سیستم macOS")?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_cl = Arc::clone(&stop);
    let child_arc = Arc::new(Mutex::new(Some(child)));

    thread::spawn(move || {
        let mut raw = [0u8; 8192];
        let mut rem: Vec<u8> = Vec::with_capacity(4);
        let mut out: Vec<f32> = Vec::with_capacity(2048);

        while !stop_cl.load(Ordering::Relaxed) {
            let n = match stdout.read(&mut raw) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            out.clear();
            let mut offset = 0usize;
            if !rem.is_empty() {
                while rem.len() < 4 && offset < n {
                    rem.push(raw[offset]);
                    offset += 1;
                }
                if rem.len() == 4 {
                    out.push(f32::from_le_bytes([rem[0], rem[1], rem[2], rem[3]]));
                    rem.clear();
                }
            }
            let body = &raw[offset..n];
            let chunks = body.chunks_exact(4);
            rem.extend_from_slice(chunks.remainder());
            for c in chunks {
                out.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
            }
            if out.is_empty() {
                continue;
            }
            let mut peak = 0.0f32;
            for &s in &out {
                let a = s.abs();
                if a > peak {
                    peak = a;
                }
            }
            let pct = ((peak * 220.0).min(100.0)) as u32;
            let prev = level.load(Ordering::Relaxed);
            level.store(pct.max(prev.saturating_sub(8)), Ordering::Relaxed);
            if let Ok(mut q) = buf.lock() {
                if q.len() < 160_000 {
                    q.extend(out.iter().copied());
                }
            }
        }
    });

    Ok(CaptureHandle::MacSysAudio {
        stop,
        child: child_arc,
    })
}

pub fn open_capture_stream(
    is_loopback: bool,
    mac_sysaudio_bin: Option<&Path>,
    buf: Arc<Mutex<VecDeque<f32>>>,
    level: Arc<AtomicU32>,
) -> Result<CaptureHandle, String> {
    #[cfg(target_os = "macos")]
    if is_loopback {
        return open_macos_system_audio(mac_sysaudio_bin, buf, level);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = mac_sysaudio_bin;

    let host = cpal::default_host();
    let (device, supported) = if is_loopback {
        let dev = host
            .default_output_device()
            .ok_or("خروجی صدای سیستم (اسپیکر/هدفون) پیدا نشد")?;
        let cfg = dev
            .default_output_config()
            .map_err(|e| format!("خطای تنظیمات صدای سیستم: {e}"))?;
        (dev, cfg)
    } else {
        let dev = host
            .default_input_device()
            .ok_or("میکروفونی روی سیستم پیدا نشد")?;
        let cfg = dev
            .default_input_config()
            .map_err(|e| format!("خطای تنظیمات میکروفون: {e}"))?;
        (dev, cfg)
    };

    let sample_format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    let mut resampler = Resampler::new(config.sample_rate.0, config.channels);
    let channels = config.channels;
    let err_fn = |err| eprintln!("Audio stream error: {err}");

    let push_f32 = move |samples: &[f32], res: &mut Resampler, b: &Arc<Mutex<VecDeque<f32>>>, lvl: &Arc<AtomicU32>| {
        let mut out = Vec::with_capacity(samples.len() / (channels as usize).max(1) + 16);
        res.process(samples, &mut out);
        if out.is_empty() {
            return;
        }
        let mut peak = 0.0f32;
        for &s in &out {
            let a = s.abs();
            if a > peak {
                peak = a;
            }
        }
        let pct = ((peak * 220.0).min(100.0)) as u32;
        let prev = lvl.load(Ordering::Relaxed);
        lvl.store(pct.max(prev.saturating_sub(8)), Ordering::Relaxed);

        if let Ok(mut q) = b.lock() {
            if q.len() < 160_000 {
                q.extend(out);
            }
        }
    };

    let stream = match sample_format {
        cpal::SampleFormat::F32 => device
            .build_input_stream(
                &config,
                move |data: &[f32], _| push_f32(data, &mut resampler, &buf, &level),
                err_fn,
                None,
            )
            .map_err(|e| format!("خطا در باز کردن استریم صدا: {e}"))?,
        cpal::SampleFormat::I16 => device
            .build_input_stream(
                &config,
                move |data: &[i16], _| {
                    let v: Vec<f32> = data.iter().map(|&x| x as f32 / 32768.0).collect();
                    push_f32(&v, &mut resampler, &buf, &level);
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("خطا در باز کردن استریم صدا: {e}"))?,
        cpal::SampleFormat::U16 => device
            .build_input_stream(
                &config,
                move |data: &[u16], _| {
                    let v: Vec<f32> = data.iter().map(|&x| (x as f32 - 32768.0) / 32768.0).collect();
                    push_f32(&v, &mut resampler, &buf, &level);
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("خطا در باز کردن استریم صدا: {e}"))?,
        cpal::SampleFormat::I32 => device
            .build_input_stream(
                &config,
                move |data: &[i32], _| {
                    let v: Vec<f32> = data.iter().map(|&x| x as f32 / 2_147_483_648.0).collect();
                    push_f32(&v, &mut resampler, &buf, &level);
                },
                err_fn,
                None,
            )
            .map_err(|e| format!("خطا در باز کردن استریم صدا: {e}"))?,
        other => return Err(format!("فرمت صوتی پشتیبانی نشده: {other:?}")),
    };

    stream.play().map_err(|e| format!("خطا در شروع ضبط صدا: {e}"))?;
    Ok(CaptureHandle::Cpal(stream))
}