use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use gv_core::decode::Resampler;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub fn open_capture_stream(
    is_loopback: bool,
    buf: Arc<Mutex<VecDeque<f32>>>,
    level: Arc<AtomicU32>,
) -> Result<cpal::Stream, String> {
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
    Ok(stream)
}