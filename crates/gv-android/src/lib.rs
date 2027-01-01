use gv_core::decode;
use gv_core::diarize::Diarizer;
use gv_core::engine::{self, ModelPool};
use gv_core::library::{self, SaveSessionInput, UpdateSessionInput};
use gv_core::models;
use gv_core::tinyasr;
use jni::objects::{JClass, JFloatArray, JString};
use jni::sys::{jboolean, jfloat, jint, jstring};
use jni::JNIEnv;
use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Instant;

enum LiveCmd {
    Push(Vec<f32>, SyncSender<String>),
    Finish(SyncSender<String>),
}

#[derive(Default)]
struct FileJobState {
    running: bool,
    done: bool,
    cancelled: bool,
    phase: String,
    active_lang: String,
    progress: f64,
    pos_sec: f64,
    dur_sec: f64,
    rtf: f64,
    error: String,
    transcript: String,
    srt: String,
}

struct AndroidRuntime {
    models_dir: Mutex<PathBuf>,
    library_dir: Mutex<PathBuf>,
    pool: Arc<ModelPool>,
    live_tx: Mutex<Option<Sender<LiveCmd>>>,
    file_state: Arc<Mutex<FileJobState>>,
    file_cancel: Arc<AtomicBool>,
}

static RUNTIME: OnceLock<AndroidRuntime> = OnceLock::new();

fn rt() -> &'static AndroidRuntime {
    RUNTIME.get_or_init(|| AndroidRuntime {
        models_dir: Mutex::new(PathBuf::new()),
        library_dir: Mutex::new(PathBuf::new()),
        pool: Arc::new(ModelPool::default()),
        live_tx: Mutex::new(None),
        file_state: Arc::new(Mutex::new(FileJobState::default())),
        file_cancel: Arc::new(AtomicBool::new(false)),
    })
}

fn jstr_to_string(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s)
        .map(|js| js.into())
        .unwrap_or_default()
}

fn to_jstring(env: &JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn parse_hotwords(csv: &str) -> Vec<String> {
    csv.split([',', '،', '\n'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

fn slice_ring(ring: &VecDeque<f32>, ring_start: u64, start_s: f32, end_s: f32) -> Vec<f32> {
    let s0 = (start_s.max(0.0) * 16000.0) as u64;
    let s1 = (end_s.max(start_s) * 16000.0) as u64;
    let len = ring.len() as u64;
    let i0 = s0.saturating_sub(ring_start).min(len) as usize;
    let i1 = s1.saturating_sub(ring_start).min(len) as usize;
    if i1 <= i0 {
        return Vec::new();
    }
    ring.range(i0..i1).copied().collect()
}

fn build_diarizer(models_dir: &Path, threshold: f32) -> Diarizer {
    rt().pool.build_diarizer(models_dir, None, threshold)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeInit<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    models_dir: JString<'local>,
) -> jstring {
    let dir_str = jstr_to_string(&mut env, &models_dir);
    let path = PathBuf::from(&dir_str);
    *rt().models_dir.lock().unwrap() = path.clone();
    let list = models::list_status(&path);
    let json = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    to_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeListModels<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let path = rt().models_dir.lock().unwrap().clone();
    let list = models::list_status(&path);
    let json = serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string());
    to_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLiveStart<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    lang_mode: JString<'local>,
    beam: jint,
    use_para: jboolean,
    diarize: jboolean,
    threshold: jfloat,
    hotwords_csv: JString<'local>,
) -> jstring {
    let lang_str = jstr_to_string(&mut env, &lang_mode);
    let hotwords = parse_hotwords(&jstr_to_string(&mut env, &hotwords_csv));
    let beam_usize = (beam.max(1) as usize).min(8);
    let want_para = use_para != 0;
    let want_diarize = diarize != 0;
    let thresh = threshold.clamp(0.30, 0.80);

    if let Some(old_tx) = rt().live_tx.lock().unwrap().take() {
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        let _ = old_tx.send(LiveCmd::Finish(done_tx));
        let _ = done_rx.recv();
    }

    let models_dir = rt().models_dir.lock().unwrap().clone();
    let pool = Arc::clone(&rt().pool);
    let (cmd_tx, cmd_rx) = mpsc::channel::<LiveCmd>();
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

    thread::spawn(move || {
        let (model_file, lang_code) = ModelPool::resolve_model_file(&lang_str, None);
        let effective_para = want_para && !want_diarize;
        let models = match pool.load(&models_dir, model_file, effective_para) {
            Ok(m) => m,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        let mut opt = tinyasr::Options::default();
        opt.beam = beam_usize;
        let mut session = match tinyasr::Session::new(&models, lang_code, opt) {
            Ok(s) => s,
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        };

        if !hotwords.is_empty() {
            let refs: Vec<&str> = hotwords.iter().map(|s| s.as_str()).collect();
            session.set_context_phrases(&refs, tinyasr::DEFAULT_CONTEXT_SCORE);
        }

        let mut diarizer = if want_diarize {
            Some(build_diarizer(&models_dir, thresh))
        } else {
            None
        };
        let has_diarizer = diarizer.is_some();

        let _ = ready_tx.send(Ok(()));

        let mut ring: VecDeque<f32> = VecDeque::with_capacity(400_000);
        let mut ring_start: u64 = 0;
        let mut last_spk: usize = 0;

        let mut process_events = |events: Vec<tinyasr::Event>, ring: &VecDeque<f32>, ring_start: u64| -> String {
            let mut commit = String::new();
            let mut partial = String::new();
            let mut replace = String::new();

            for ev in events {
                match ev {
                    tinyasr::Event::Commit(words) => {
                        let mut piece = String::new();
                        engine::append_words(&mut piece, &words);
                        if piece.trim().is_empty() {
                            continue;
                        }
                        if let Some(ref mut d) = diarizer {
                            let s0 = words.first().map(|w| w.start).unwrap_or(0.0);
                            let s1 = words.last().map(|w| w.end).unwrap_or(s0);
                            let seg = slice_ring(ring, ring_start, s0, s1);
                            let spk = d.identify(&seg);
                            if spk != last_spk {
                                last_spk = spk;
                                if !commit.is_empty() {
                                    commit.push('\n');
                                }
                                commit.push_str(&format!("[گوینده {spk}]: "));
                            } else if !commit.is_empty() && !commit.ends_with('\n') {
                                commit.push(' ');
                            }
                        } else if !commit.is_empty() && !piece.starts_with('\n') && !commit.ends_with('\n') {
                            commit.push(' ');
                        }
                        commit.push_str(&piece);
                    }
                    tinyasr::Event::Partial { open, tail } => {
                        partial.clear();
                        engine::append_words(&mut partial, &open);
                        engine::append_words(&mut partial, &tail);
                    }
                    tinyasr::Event::Replace(words) if !has_diarizer => {
                        replace.clear();
                        engine::append_words(&mut replace, &words);
                    }
                    _ => {}
                }
            }

            serde_json::json!({
                "commit": commit,
                "partial": partial,
                "replace": replace
            })
            .to_string()
        };

        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                LiveCmd::Push(chunk, reply) => {
                    if has_diarizer {
                        ring.extend(chunk.iter().copied());
                        if ring.len() > 400_000 {
                            let drop_n = ring.len() - 400_000;
                            ring.drain(..drop_n);
                            ring_start += drop_n as u64;
                        }
                    }
                    let evs = session.push(&chunk);
                    let out = process_events(evs, &ring, ring_start);
                    let _ = reply.send(out);
                }
                LiveCmd::Finish(reply) => {
                    let evs = session.finish();
                    let out = process_events(evs, &ring, ring_start);
                    let _ = reply.send(out);
                    break;
                }
            }
        }
    });

    match ready_rx.recv() {
        Ok(Ok(())) => {
            *rt().live_tx.lock().unwrap() = Some(cmd_tx);
            to_jstring(&env, "")
        }
        Ok(Err(e)) => to_jstring(&env, &e),
        Err(_) => to_jstring(&env, "راه‌اندازی موتور زنده ناموفق بود"),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLivePush<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    pcm: JFloatArray<'local>,
) -> jstring {
    let len = env.get_array_length(&pcm).unwrap_or(0).max(0) as usize;
    if len == 0 {
        return to_jstring(&env, r#"{"commit":"","partial":"","replace":""}"#);
    }
    let mut buf = vec![0.0f32; len];
    if env.get_float_array_region(&pcm, 0, &mut buf).is_err() {
        return to_jstring(&env, r#"{"commit":"","partial":"","replace":""}"#);
    }
    let tx_opt = rt().live_tx.lock().unwrap().clone();
    if let Some(tx) = tx_opt {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if tx.send(LiveCmd::Push(buf, reply_tx)).is_ok() {
            if let Ok(json) = reply_rx.recv() {
                return to_jstring(&env, &json);
            }
        }
    }
    to_jstring(&env, r#"{"commit":"","partial":"","replace":""}"#)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLiveFinish<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let tx_opt = rt().live_tx.lock().unwrap().take();
    if let Some(tx) = tx_opt {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if tx.send(LiveCmd::Finish(reply_tx)).is_ok() {
            if let Ok(json) = reply_rx.recv() {
                return to_jstring(&env, &json);
            }
        }
    }
    to_jstring(&env, r#"{"commit":"","partial":"","replace":""}"#)
}

fn detect_lang_pcm_file(pcm_path: &Path, models_dir: &Path) -> Result<String, String> {
    let mut f = File::open(pcm_path).map_err(|e| e.to_string())?;
    let max_bytes = 16_000 * 45 * 4;
    let mut raw = vec![0u8; max_bytes];
    let n = f.read(&mut raw).map_err(|e| e.to_string())?;
    let mut pcm = Vec::with_capacity(n / 4);
    for ch in raw[..n].chunks_exact(4) {
        pcm.push(f32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
    }
    if pcm.is_empty() {
        return Ok("fa".to_string());
    }
    let lid_bytes = fs::read(models_dir.join("tinylid.bin")).map_err(|_| "مدل tinylid.bin پیدا نشد")?;
    let vad_bytes = fs::read(models_dir.join("silero_vad.onnx")).map_err(|_| "مدل silero_vad.onnx پیدا نشد")?;
    let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes).map_err(|e| format!("tinylid: {e:?}"))?;
    lid.set_vad(&vad_bytes).map_err(|e| format!("vad: {e:?}"))?;
    Ok(lid.detect(&pcm, &["fa", "en"]).map(|(l, _)| l).unwrap_or_else(|| "fa".to_string()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeStartFileJob<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    input_path: JString<'local>,
    is_raw_pcm_16k: jboolean,
    cleanup_after: jboolean,
    lang_mode: JString<'local>,
    beam: jint,
    use_para: jboolean,
    diarize: jboolean,
    threshold: jfloat,
    hotwords_csv: JString<'local>,
) -> jstring {
    let path = PathBuf::from(jstr_to_string(&mut env, &input_path));
    let raw_pcm = is_raw_pcm_16k != 0;
    let should_cleanup = cleanup_after != 0;
    let lang_str = jstr_to_string(&mut env, &lang_mode);
    let beam_usize = (beam.max(1) as usize).min(8);
    let want_para = use_para != 0;
    let want_diarize = diarize != 0;
    let thresh = threshold.clamp(0.30, 0.80);
    let hotwords = parse_hotwords(&jstr_to_string(&mut env, &hotwords_csv));

    let state = Arc::clone(&rt().file_state);
    {
        let mut st = state.lock().unwrap();
        if st.running {
            return to_jstring(&env, "پردازش فایل دیگری هم‌اکنون در حال اجرا است");
        }
        *st = FileJobState {
            running: true,
            phase: "در حال بارگذاری مدل...".to_string(),
            ..Default::default()
        };
    }

    let cancel = Arc::clone(&rt().file_cancel);
    cancel.store(false, Ordering::Relaxed);
    let models_dir = rt().models_dir.lock().unwrap().clone();
    let pool = Arc::clone(&rt().pool);

    thread::spawn(move || {
        let run_res: Result<(), String> = (|| {
            let dur = if raw_pcm {
                fs::metadata(&path)
                    .map(|m| (m.len() as f64) / 4.0 / 16000.0)
                    .unwrap_or(0.0)
            } else {
                decode::probe_duration_native(&path).unwrap_or(0.0)
            };
            state.lock().unwrap().dur_sec = dur;

            let detected = if lang_str == "auto" {
                state.lock().unwrap().phase = "تشخیص خودکار زبان...".to_string();
                if raw_pcm {
                    Some(detect_lang_pcm_file(&path, &models_dir)?)
                } else {
                    let mut pcm = Vec::with_capacity(16_000 * 45);
                    let dummy = AtomicBool::new(false);
                    let _ = decode::stream_audio_native(&path, &dummy, |c| {
                        if pcm.len() < 16_000 * 45 {
                            pcm.extend_from_slice(c);
                        }
                    });
                    if pcm.is_empty() {
                        Some("fa".to_string())
                    } else {
                        let lid_bytes = fs::read(models_dir.join("tinylid.bin")).map_err(|_| "tinylid.bin پیدا نشد")?;
                        let vad_bytes = fs::read(models_dir.join("silero_vad.onnx")).map_err(|_| "silero_vad.onnx پیدا نشد")?;
                        let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes).map_err(|e| format!("{e:?}"))?;
                        lid.set_vad(&vad_bytes).map_err(|e| format!("{e:?}"))?;
                        Some(lid.detect(&pcm, &["fa", "en"]).map(|(l, _)| l).unwrap_or_else(|| "fa".to_string()))
                    }
                }
            } else {
                None
            };

            if cancel.load(Ordering::Relaxed) {
                return Ok(());
            }

            let (model_file, lang_code) = ModelPool::resolve_model_file(&lang_str, detected.as_deref());
            let effective_para = want_para && !want_diarize;
            let models = pool.load(&models_dir, model_file, effective_para)?;

            let mut diarizer = if want_diarize {
                state.lock().unwrap().phase = "آماده‌سازی مدل تشخیص گوینده...".to_string();
                Some(build_diarizer(&models_dir, thresh))
            } else {
                None
            };
            let has_diarizer = diarizer.is_some();

            {
                let mut st = state.lock().unwrap();
                let tag = match &diarizer {
                    Some(d) if d.is_neural() => " + CAM++",
                    Some(_) => " + پایه",
                    None => "",
                };
                st.active_lang = format!("{lang_code} ({model_file}){tag}");
                st.phase = "در حال تبدیل گفتار به متن...".to_string();
            }

            let mut tx = tinyasr::Transcription::new(&models, lang_code, beam_usize)
                .map_err(|e| format!("خطا در ساخت جلسه پردازش: {e}"))?;
            if !hotwords.is_empty() {
                let refs: Vec<&str> = hotwords.iter().map(|s| s.as_str()).collect();
                tx.set_context_phrases(&refs, tinyasr::DEFAULT_CONTEXT_SCORE);
            }

            let mut ring: VecDeque<f32> = VecDeque::new();
            let mut ring_start: u64 = 0;
            let mut last_spk: usize = 0;
            let mut all_words: Vec<(Option<usize>, tinyasr::Word)> = Vec::new();
            let started = Instant::now();
            let mut samples_fed: u64 = 0;

            let mut emit_piece = |words: Vec<tinyasr::Word>, ring: &VecDeque<f32>, ring_start: u64, pos: f64| {
                let mut piece = String::new();
                engine::append_words(&mut piece, &words);
                if piece.trim().is_empty() {
                    return;
                }
                let mut spk_opt = None;
                let mut prefix = String::new();
                if let Some(ref mut d) = diarizer {
                    let s0 = words.first().map(|w| w.start).unwrap_or(0.0);
                    let s1 = words.last().map(|w| w.end).unwrap_or(s0);
                    let seg = slice_ring(ring, ring_start, s0, s1);
                    let spk = d.identify(&seg);
                    spk_opt = Some(spk);
                    if spk != last_spk {
                        last_spk = spk;
                        prefix = format!("\n[گوینده {spk}]: ");
                    }
                }
                for w in words {
                    all_words.push((spk_opt, w));
                }
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let pct = if dur > 0.0 { (pos / dur * 100.0).min(99.5) } else { 0.0 };

                let mut st = state.lock().unwrap();
                if !prefix.is_empty() {
                    if st.transcript.is_empty() {
                        st.transcript.push_str(prefix.trim_start_matches('\n'));
                    } else {
                        st.transcript.push_str(&prefix);
                    }
                } else if !st.transcript.is_empty() && !piece.starts_with('\n') && !st.transcript.ends_with('\n') {
                    st.transcript.push(' ');
                }
                st.transcript.push_str(&piece);
                st.pos_sec = pos;
                st.progress = pct;
                st.rtf = pos / elapsed;
            };

            if raw_pcm {
                let mut f = File::open(&path).map_err(|e| format!("خطا در باز کردن فایل صوتی موقت: {e}"))?;
                let mut raw_buf = [0u8; 64_000];
                let mut rem: Vec<u8> = Vec::with_capacity(4);
                let mut pcm_buf: Vec<f32> = Vec::with_capacity(16_004);
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let n = f.read(&mut raw_buf).map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    pcm_buf.clear();
                    let mut off = 0usize;
                    if !rem.is_empty() {
                        while rem.len() < 4 && off < n {
                            rem.push(raw_buf[off]);
                            off += 1;
                        }
                        if rem.len() == 4 {
                            pcm_buf.push(f32::from_le_bytes([rem[0], rem[1], rem[2], rem[3]]));
                            rem.clear();
                        }
                    }
                    let body = &raw_buf[off..n];
                    let chunks = body.chunks_exact(4);
                    rem.extend_from_slice(chunks.remainder());
                    for c in chunks {
                        pcm_buf.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                    }
                    if !pcm_buf.is_empty() {
                        samples_fed += pcm_buf.len() as u64;
                        if has_diarizer {
                            ring.extend(pcm_buf.iter().copied());
                            if ring.len() > 640_000 {
                                let drop_n = ring.len() - 640_000;
                                ring.drain(..drop_n);
                                ring_start += drop_n as u64;
                            }
                        }
                        tx.push(&pcm_buf);
                        let mut emitted = false;
                        while let Some(words) = tx.next() {
                            emitted = true;
                            let pos = tx.position() as f64;
                            emit_piece(words, &ring, ring_start, pos);
                        }
                        // Keep progress bar moving smoothly even during silence/music segments
                        if !emitted && dur > 0.0 {
                            let pos = (samples_fed as f64 / 16000.0).min(dur);
                            let elapsed = started.elapsed().as_secs_f64().max(0.05);
                            let mut st = state.lock().unwrap();
                            st.pos_sec = pos;
                            st.progress = (pos / dur * 100.0).min(99.0);
                            st.rtf = pos / elapsed;
                        }
                    }
                }
            } else {
                decode::stream_audio_native(&path, &cancel, |chunk| {
                    samples_fed += chunk.len() as u64;
                    if has_diarizer {
                        ring.extend(chunk.iter().copied());
                        if ring.len() > 640_000 {
                            let drop_n = ring.len() - 640_000;
                            ring.drain(..drop_n);
                            ring_start += drop_n as u64;
                        }
                    }
                    tx.push(chunk);
                    let mut emitted = false;
                    while let Some(words) = tx.next() {
                        emitted = true;
                        let pos = tx.position() as f64;
                        emit_piece(words, &ring, ring_start, pos);
                    }
                    if !emitted && dur > 0.0 {
                        let pos = (samples_fed as f64 / 16000.0).min(dur);
                        let elapsed = started.elapsed().as_secs_f64().max(0.05);
                        let mut st = state.lock().unwrap();
                        st.pos_sec = pos;
                        st.progress = (pos / dur * 100.0).min(99.0);
                        st.rtf = pos / elapsed;
                    }
                })?;
            }

            if !cancel.load(Ordering::Relaxed) {
                tx.finish();
                while let Some(words) = tx.next() {
                    let pos = tx.position() as f64;
                    emit_piece(words, &ring, ring_start, pos);
                }
            }

            let srt = engine::words_to_srt(&all_words);
            let elapsed = started.elapsed().as_secs_f64().max(0.05);
            let mut st = state.lock().unwrap();
            st.pos_sec = dur.max(tx.position() as f64);
            if !cancel.load(Ordering::Relaxed) {
                st.progress = 100.0;
            }
            st.rtf = st.pos_sec / elapsed;
            st.srt = srt;
            Ok(())
        })();

        // Always remove temporary decoded cache file to keep phone storage clean
        if should_cleanup {
            let _ = fs::remove_file(&path);
        }

        let was_cancelled = cancel.load(Ordering::Relaxed);
        let mut st = state.lock().unwrap();
        st.running = false;
        st.cancelled = was_cancelled;
        if let Err(e) = run_res {
            st.error = e;
            st.phase = "خطا".to_string();
        } else {
            st.done = !was_cancelled;
            st.phase = if st.done { "تکمیل شد" } else { "متوقف شد" }.to_string();
        }
    });

    to_jstring(&env, "")
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeCancelFileJob(
    _env: JNIEnv,
    _cls: JClass,
) {
    rt().file_cancel.store(true, Ordering::Relaxed);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeGetFileStateDelta<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    since_bytes: jint,
) -> jstring {
    let st = rt().file_state.lock().unwrap();
    let total_len = st.transcript.len();
    let idx = (since_bytes.max(0) as usize).min(total_len);
    let delta = if st.transcript.is_char_boundary(idx) {
        &st.transcript[idx..]
    } else {
        ""
    };
    let json = serde_json::json!({
        "running": st.running,
        "done": st.done,
        "cancelled": st.cancelled,
        "phase": st.phase,
        "active_lang": st.active_lang,
        "progress": st.progress,
        "pos_sec": st.pos_sec,
        "dur_sec": st.dur_sec,
        "rtf": st.rtf,
        "error": st.error,
        "total_len": total_len,
        "delta": delta,
        "has_srt": !st.srt.is_empty()
    })
    .to_string();
    to_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeGetFileSrt<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let st = rt().file_state.lock().unwrap();
    to_jstring(&env, &st.srt)
}
// ================= Library & Folders JNI Bridge =================
fn ok_json<T: serde::Serialize>(val: &T) -> String {
    serde_json::json!({ "ok": true, "data": val }).to_string()
}

fn err_json(msg: &str) -> String {
    serde_json::json!({ "ok": false, "error": msg }).to_string()
}

fn lib_root() -> PathBuf {
    rt().library_dir.lock().unwrap().clone()
}

fn split_csv_tags(csv: &str) -> Vec<String> {
    csv.split([',', '،', '\n'])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibInit<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    library_dir: JString<'local>,
) -> jstring {
    let dir = PathBuf::from(jstr_to_string(&mut env, &library_dir));
    let _ = fs::create_dir_all(&dir);
    *rt().library_dir.lock().unwrap() = dir.clone();
    let folders = library::list_folders(&dir);
    to_jstring(&env, &ok_json(&folders))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibListFolders<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let folders = library::list_folders(&lib_root());
    to_jstring(&env, &ok_json(&folders))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibCreateFolder<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    name: JString<'local>,
    icon: JString<'local>,
    color: JString<'local>,
    hotwords_extra: JString<'local>,
) -> jstring {
    let n = jstr_to_string(&mut env, &name);
    let ic = jstr_to_string(&mut env, &icon);
    let col = jstr_to_string(&mut env, &color);
    let hw = jstr_to_string(&mut env, &hotwords_extra);
    let res = match library::create_folder(&lib_root(), &n, &ic, &col, "", &hw) {
        Ok(f) => ok_json(&f),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibUpdateFolder<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
    name: JString<'local>,
    icon: JString<'local>,
    color: JString<'local>,
    hotwords_extra: JString<'local>,
) -> jstring {
    let fid = jstr_to_string(&mut env, &id);
    let n = jstr_to_string(&mut env, &name);
    let ic = jstr_to_string(&mut env, &icon);
    let col = jstr_to_string(&mut env, &color);
    let hw = jstr_to_string(&mut env, &hotwords_extra);
    let res = match library::update_folder(&lib_root(), &fid, &n, &ic, &col, "", &hw) {
        Ok(f) => ok_json(&f),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibDeleteFolder<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
    delete_files: jboolean,
) -> jstring {
    let fid = jstr_to_string(&mut env, &id);
    let res = match library::delete_folder(&lib_root(), &fid, delete_files != 0) {
        Ok(()) => ok_json(&true),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibListSessions<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    folder_filter: JString<'local>,
) -> jstring {
    let filt = jstr_to_string(&mut env, &folder_filter);
    let opt = if filt == "__all__" { None } else { Some(filt.as_str()) };
    let list = library::list_sessions(&lib_root(), opt);
    to_jstring(&env, &ok_json(&list))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibGetSession<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
) -> jstring {
    let sid = jstr_to_string(&mut env, &id);
    let res = match library::get_session(&lib_root(), &sid) {
        Ok(d) => ok_json(&d),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibSaveSession<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    folder_id: JString<'local>,
    title: JString<'local>,
    transcript: JString<'local>,
    srt: JString<'local>,
    source: JString<'local>,
    lang: JString<'local>,
    duration_sec: jfloat,
    tags_csv: JString<'local>,
    notes: JString<'local>,
) -> jstring {
    let input = SaveSessionInput {
        folder_id: jstr_to_string(&mut env, &folder_id),
        title: jstr_to_string(&mut env, &title),
        transcript: jstr_to_string(&mut env, &transcript),
        srt: jstr_to_string(&mut env, &srt),
        source: jstr_to_string(&mut env, &source),
        lang: jstr_to_string(&mut env, &lang),
        duration_sec: duration_sec as f64,
        tags: split_csv_tags(&jstr_to_string(&mut env, &tags_csv)),
        notes: jstr_to_string(&mut env, &notes),
    };
    let res = match library::save_session(&lib_root(), input) {
        Ok(d) => ok_json(&d),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibUpdateSession<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
    title: JString<'local>,
    transcript: JString<'local>,
    srt: JString<'local>,
    update_srt: jboolean,
    tags_csv: JString<'local>,
    notes: JString<'local>,
    pinned: jboolean,
) -> jstring {
    let srt_val = jstr_to_string(&mut env, &srt);
    let input = UpdateSessionInput {
        id: jstr_to_string(&mut env, &id),
        title: jstr_to_string(&mut env, &title),
        transcript: jstr_to_string(&mut env, &transcript),
        srt: if update_srt != 0 { Some(srt_val) } else { None },
        tags: split_csv_tags(&jstr_to_string(&mut env, &tags_csv)),
        notes: jstr_to_string(&mut env, &notes),
        pinned: pinned != 0,
    };
    let res = match library::update_session(&lib_root(), input) {
        Ok(d) => ok_json(&d),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibMoveSession<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
    target_folder_id: JString<'local>,
) -> jstring {
    let sid = jstr_to_string(&mut env, &id);
    let tfid = jstr_to_string(&mut env, &target_folder_id);
    let res = match library::move_session(&lib_root(), &sid, &tfid) {
        Ok(v) => ok_json(&v),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibDeleteSession<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
) -> jstring {
    let sid = jstr_to_string(&mut env, &id);
    let res = match library::delete_session(&lib_root(), &sid) {
        Ok(()) => ok_json(&true),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibRenameSpeakers<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
    mapping_json: JString<'local>,
) -> jstring {
    let sid = jstr_to_string(&mut env, &id);
    let raw_map = jstr_to_string(&mut env, &mapping_json);
    let pairs: Vec<(String, String)> = serde_json::from_str(&raw_map).unwrap_or_default();
    let res = match library::rename_speakers(&lib_root(), &sid, &pairs) {
        Ok(d) => ok_json(&d),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibSearch<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    query: JString<'local>,
) -> jstring {
    let q = jstr_to_string(&mut env, &query);
    let hits = library::search_sessions(&lib_root(), &q);
    to_jstring(&env, &ok_json(&hits))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibMergeSessions<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    ids_json: JString<'local>,
    format: JString<'local>,
) -> jstring {
    let raw_ids = jstr_to_string(&mut env, &ids_json);
    let fmt = jstr_to_string(&mut env, &format);
    let ids: Vec<String> = serde_json::from_str(&raw_ids).unwrap_or_default();
    let res = match library::merge_sessions(&lib_root(), &ids, &fmt) {
        Ok(text) => ok_json(&text),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}