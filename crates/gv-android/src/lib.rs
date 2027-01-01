use gv_core::decode;
use gv_core::diarize::{self, Diarizer, SpeakerLock};
use gv_core::engine::{self, ModelPool};
use gv_core::library::{self, SaveSessionInput, UpdateSessionInput};
use gv_core::models;
use gv_core::tinyasr;
use gv_core::voiceprints;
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
    LockSpeaker(usize, SyncSender<String>),
    Finish(SyncSender<String>),
}

#[derive(Clone)]
struct SpeakerRunOptions {
    max_speakers: usize,
    voiceprint_id: String,
    lock_threshold: f32,
}

impl Default for SpeakerRunOptions {
    fn default() -> Self {
        Self {
            max_speakers: 10,
            voiceprint_id: String::new(),
            lock_threshold: 0.48,
        }
    }
}

#[derive(Default)]
struct FileJobState {
    running: bool,
    done: bool,
    cancelled: bool,
    reset_pending: bool,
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
    voiceprints_path: Mutex<PathBuf>,
    speaker_opts: Mutex<SpeakerRunOptions>,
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
        voiceprints_path: Mutex::new(PathBuf::new()),
        speaker_opts: Mutex::new(SpeakerRunOptions::default()),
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

fn ok_json<T: serde::Serialize>(val: &T) -> String {
    serde_json::json!({ "ok": true, "data": val }).to_string()
}

fn err_json(msg: &str) -> String {
    serde_json::json!({ "ok": false, "error": msg }).to_string()
}

fn parse_hotwords(csv: &str) -> Vec<String> {
    csv.split([',', '،', '\n'])
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

fn slice_ring(ring: &VecDeque<f32>, ring_start: u64, start_s: f32, end_s: f32) -> Vec<f32> {
    let mut s0 = (start_s.max(0.0) * 16000.0) as u64;
    let mut s1 = (end_s.max(start_s) * 16000.0) as u64;
    if s1.saturating_sub(s0) < 16_000 {
        s0 = s0.saturating_sub(2400);
        s1 = s1.saturating_add(2400);
    }
    let len = ring.len() as u64;
    let i0 = s0.saturating_sub(ring_start).min(len) as usize;
    let i1 = s1.saturating_sub(ring_start).min(len) as usize;
    if i1 <= i0 {
        return Vec::new();
    }
    ring.range(i0..i1).copied().collect()
}

fn build_diarizer(models_dir: &Path, threshold: f32, max_speakers: usize) -> Diarizer {
    rt().pool.build_diarizer_with_max(models_dir, None, threshold, max_speakers)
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
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeSetSpeakerOptions<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    max_speakers: jint,
    voiceprint_id: JString<'local>,
    lock_threshold: jfloat,
) {
    let vp_id = jstr_to_string(&mut env, &voiceprint_id);
    let mut opts = rt().speaker_opts.lock().unwrap();
    opts.max_speakers = (max_speakers.max(2) as usize).min(20);
    opts.voiceprint_id = vp_id;
    opts.lock_threshold = lock_threshold.clamp(0.30, 0.75);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLiveLockSpeaker<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
    speaker_num: jint,
) -> jstring {
    let spk = speaker_num.max(0) as usize;
    let tx_opt = rt().live_tx.lock().unwrap().clone();
    if let Some(tx) = tx_opt {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        if tx.send(LiveCmd::LockSpeaker(spk, reply_tx)).is_ok() {
            if let Ok(json) = reply_rx.recv() {
                return to_jstring(&env, &json);
            }
        }
    }
    to_jstring(&env, &err_json("جلسه زنده فعالی وجود ندارد"))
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
    let vp_path = rt().voiceprints_path.lock().unwrap().clone();
    let spk_opts = rt().speaker_opts.lock().unwrap().clone();
    let pool = Arc::clone(&rt().pool);
    let (cmd_tx, cmd_rx) = mpsc::channel::<LiveCmd>();
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);

    thread::spawn(move || {
        let (model_file, lang_code) = ModelPool::resolve_model_file(&lang_str, None);
        let initial_vp = if !spk_opts.voiceprint_id.is_empty() && !vp_path.as_os_str().is_empty() {
            voiceprints::get_voiceprint(&vp_path, &spk_opts.voiceprint_id)
        } else {
            None
        };
        let has_vp_lock = initial_vp.is_some();
        let need_audio_ring = want_diarize || has_vp_lock;
        let effective_para = want_para && !want_diarize && !has_vp_lock;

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

        let mut diarizer = if need_audio_ring {
            Some(build_diarizer(&models_dir, thresh, spk_opts.max_speakers))
        } else {
            None
        };

        let mut active_lock: Option<SpeakerLock> = initial_vp.as_ref().map(|vp| {
            let impostors = voiceprints::get_other_embeddings(&vp_path, &vp.id);
            SpeakerLock::with_impostors(vp.embedding.clone(), impostors, spk_opts.lock_threshold)
        });
        let mut locked_speaker_num: usize = 0;
        let mut locked_name: String = initial_vp.map(|v| v.name).unwrap_or_default();
        let mut dropped_count: usize = 0;

        let _ = ready_tx.send(Ok(()));

        let mut ring: VecDeque<f32> = VecDeque::with_capacity(400_000);
        let mut ring_start: u64 = 0;
        let mut last_spk: usize = 0;

        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                LiveCmd::LockSpeaker(spk_num, reply) => {
                    if spk_num == 0 {
                        active_lock = None;
                        locked_speaker_num = 0;
                        locked_name.clear();
                        let _ = reply.send(ok_json(&serde_json::json!({
                            "locked_speaker": 0,
                            "locked_name": ""
                        })));
                    } else if let Some(ref d) = diarizer {
                        if let Some(cent) = d.centroid(spk_num) {
                            let impostors = d.other_centroids(spk_num);
                            active_lock = Some(SpeakerLock::with_impostors(cent, impostors, spk_opts.lock_threshold));
                            locked_speaker_num = spk_num;
                            locked_name = format!("گوینده {spk_num}");
                            let _ = reply.send(ok_json(&serde_json::json!({
                                "locked_speaker": spk_num,
                                "locked_name": locked_name
                            })));
                        } else {
                            let _ = reply.send(err_json("این گوینده هنوز در جلسه شناسایی نشده است"));
                        }
                    } else {
                        let _ = reply.send(err_json("تشخیص گوینده در این جلسه فعال نیست"));
                    }
                }
                LiveCmd::Push(chunk, reply) => {
                    if need_audio_ring {
                        ring.extend(chunk.iter().copied());
                        if ring.len() > 400_000 {
                            let drop_n = ring.len() - 400_000;
                            ring.drain(..drop_n);
                            ring_start += drop_n as u64;
                        }
                    }
                    let evs = session.push(&chunk);
                    let mut commit = String::new();
                    let mut partial = String::new();
                    let mut replace = String::new();

                    for ev in evs {
                        match ev {
                            tinyasr::Event::Commit(words) => {
                                let mut piece = String::new();
                                engine::append_words(&mut piece, &words);
                                if piece.trim().is_empty() {
                                    continue;
                                }
                                let s0 = words.first().map(|w| w.start).unwrap_or(0.0);
                                let s1 = words.last().map(|w| w.end).unwrap_or(s0);

                                // 1. If Speaker Lock is active, verify utterance belongs to target speaker
                                if let Some(ref mut lock) = active_lock {
                                    let seg = slice_ring(&ring, ring_start, s0, s1);
                                    let emb = diarizer
                                        .as_mut()
                                        .and_then(|d| d.extract_embedding(&seg));
                                    let (matched, _sim) = lock.check(emb.as_deref(), s0, s1, seg.len());
                                    if !matched {
                                        dropped_count += 1;
                                        continue;
                                    }
                                    if want_diarize && !locked_name.is_empty() {
                                        if last_spk != 999 {
                                            last_spk = 999;
                                            if !commit.is_empty() {
                                                commit.push('\n');
                                            }
                                            commit.push_str(&format!("[{locked_name}]: "));
                                        } else if !commit.is_empty() && !commit.ends_with('\n') {
                                            commit.push(' ');
                                        }
                                    } else if !commit.is_empty() && !piece.starts_with('\n') && !commit.ends_with('\n') {
                                        commit.push(' ');
                                    }
                                    commit.push_str(&piece);
                                } else if want_diarize {
                                    if let Some(ref mut d) = diarizer {
                                        let seg = slice_ring(&ring, ring_start, s0, s1);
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
                                    }
                                    commit.push_str(&piece);
                                } else {
                                    if !commit.is_empty() && !piece.starts_with('\n') && !commit.ends_with('\n') {
                                        commit.push(' ');
                                    }
                                    commit.push_str(&piece);
                                }
                            }
                            tinyasr::Event::Partial { open, tail } => {
                                partial.clear();
                                engine::append_words(&mut partial, &open);
                                engine::append_words(&mut partial, &tail);
                            }
                            tinyasr::Event::Replace(words) if !need_audio_ring => {
                                replace.clear();
                                engine::append_words(&mut replace, &words);
                            }
                            _ => {}
                        }
                    }

                    let spk_count = diarizer.as_ref().map(|d| d.speaker_count()).unwrap_or(0);
                    let out = serde_json::json!({
                        "commit": commit,
                        "partial": partial,
                        "replace": replace,
                        "speakers_count": spk_count,
                        "locked_speaker": locked_speaker_num,
                        "locked_name": locked_name,
                        "dropped_count": dropped_count
                    })
                    .to_string();
                    let _ = reply.send(out);
                }
                LiveCmd::Finish(reply) => {
                    let evs = session.finish();
                    let mut commit = String::new();
                    for ev in evs {
                        if let tinyasr::Event::Commit(words) = ev {
                            let mut piece = String::new();
                            engine::append_words(&mut piece, &words);
                            if piece.trim().is_empty() {
                                continue;
                            }
                            if let Some(ref mut lock) = active_lock {
                                let s0 = words.first().map(|w| w.start).unwrap_or(0.0);
                                let s1 = words.last().map(|w| w.end).unwrap_or(s0);
                                let seg = slice_ring(&ring, ring_start, s0, s1);
                                let emb = diarizer
                                    .as_mut()
                                    .and_then(|d| d.extract_embedding(&seg));
                                if !lock.check(emb.as_deref(), s0, s1, seg.len()).0 {
                                    continue;
                                }
                            }
                            if !commit.is_empty() && !commit.ends_with('\n') {
                                commit.push(' ');
                            }
                            commit.push_str(&piece);
                        }
                    }
                    let out = serde_json::json!({
                        "commit": commit,
                        "partial": "",
                        "replace": ""
                    })
                    .to_string();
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
    let max_spk = rt().speaker_opts.lock().unwrap().max_speakers;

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
                Some(build_diarizer(&models_dir, thresh, max_spk))
            } else {
                None
            };
            let has_diarizer = diarizer.is_some();

            {
                let mut st = state.lock().unwrap();
                let tag = match &diarizer {
                    Some(d) if d.is_neural() => format!(" + CAM++ (سقف {max_spk})"),
                    Some(_) => " + پایه".to_string(),
                    None => String::new(),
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
            // Store utterance segments for 2-Pass Global Agglomerative Clustering
            let mut seg_pieces: Vec<(String, Vec<tinyasr::Word>, Option<Vec<f32>>)> = Vec::new();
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
                    let (spk, emb_opt) = d.identify_with_emb(&seg);
                    spk_opt = Some(spk);
                    if spk != last_spk {
                        last_spk = spk;
                        prefix = format!("\n[گوینده {spk}]: ");
                    }
                    seg_pieces.push((piece.clone(), words.clone(), emb_opt));
                }
                for w in words {
                    all_words.push((spk_opt, w));
                }
                let elapsed = started.elapsed().as_secs_f64().max(0.05);
                let pct = if dur > 0.0 { (pos / dur * 100.0).min(98.5) } else { 0.0 };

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
                        if !emitted && dur > 0.0 {
                            let pos = (samples_fed as f64 / 16000.0).min(dur);
                            let elapsed = started.elapsed().as_secs_f64().max(0.05);
                            let mut st = state.lock().unwrap();
                            st.pos_sec = pos;
                            st.progress = (pos / dur * 100.0).min(98.5);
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
                        st.progress = (pos / dur * 100.0).min(98.5);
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

            // Pass 2: Global Agglomerative Clustering refinement when diarization is enabled
            let srt = if has_diarizer && !seg_pieces.is_empty() && !cancel.load(Ordering::Relaxed) {
                state.lock().unwrap().phase = "بهینه‌سازی سراسری گویندگان (مرحله دوم)...".to_string();
                let embs: Vec<Option<Vec<f32>>> = seg_pieces.iter().map(|(_, _, e)| e.clone()).collect();
                let labels = diarize::cluster_embeddings_offline(&embs, thresh, max_spk);
                let mut relabeled_segs: Vec<(usize, String)> = Vec::with_capacity(seg_pieces.len());
                let mut relabeled_words: Vec<(Option<usize>, tinyasr::Word)> = Vec::new();
                for ((piece, words, _), spk) in seg_pieces.into_iter().zip(labels.into_iter()) {
                    relabeled_segs.push((spk, piece));
                    for w in words {
                        relabeled_words.push((Some(spk), w));
                    }
                }
                let final_txt = engine::rebuild_diarized_transcript(&relabeled_segs);
                let mut st = state.lock().unwrap();
                st.transcript = final_txt;
                st.reset_pending = true;
                engine::words_to_srt(&relabeled_words)
            } else {
                engine::words_to_srt(&all_words)
            };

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
    let mut st = rt().file_state.lock().unwrap();
    let total_len = st.transcript.len();
    let reset = st.reset_pending || (since_bytes.max(0) as usize) > total_len;
    st.reset_pending = false;
    let idx = (since_bytes.max(0) as usize).min(total_len);
    let (delta, full_text) = if reset {
        ("", st.transcript.as_str())
    } else if st.transcript.is_char_boundary(idx) {
        (&st.transcript[idx..], "")
    } else {
        ("", "")
    };
    let json = serde_json::json!({
        "running": st.running,
        "done": st.done,
        "cancelled": st.cancelled,
        "reset": reset,
        "full_text": full_text,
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

// ================= Voiceprints JNI Bridge =================
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeVpInit<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    vp_path: JString<'local>,
) -> jstring {
    let p = PathBuf::from(jstr_to_string(&mut env, &vp_path));
    *rt().voiceprints_path.lock().unwrap() = p.clone();
    let list = voiceprints::list_voiceprints(&p);
    to_jstring(&env, &ok_json(&list))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeVpList<'local>(
    env: JNIEnv<'local>,
    _cls: JClass<'local>,
) -> jstring {
    let p = rt().voiceprints_path.lock().unwrap().clone();
    let list = voiceprints::list_voiceprints(&p);
    to_jstring(&env, &ok_json(&list))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeVpEnroll<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    name: JString<'local>,
    pcm: JFloatArray<'local>,
) -> jstring {
    let n_str = jstr_to_string(&mut env, &name);
    let len = env.get_array_length(&pcm).unwrap_or(0).max(0) as usize;
    let mut buf = vec![0.0f32; len];
    if len == 0 || env.get_float_array_region(&pcm, 0, &mut buf).is_err() {
        return to_jstring(&env, &err_json("صدا به درستی ضبط نشد"));
    }
    let models_dir = rt().models_dir.lock().unwrap().clone();
    let vp_path = rt().voiceprints_path.lock().unwrap().clone();
    let res = match rt().pool.load_diarizer_embedder(&models_dir, None) {
        Some(mut emb) => match voiceprints::enroll_voiceprint(&vp_path, &n_str, &buf, emb.as_mut()) {
            Ok(s) => ok_json(&s),
            Err(e) => err_json(&e),
        },
        None => err_json("مدل عصبی CAM++ آماده نیست"),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeVpRename<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
    new_name: JString<'local>,
) -> jstring {
    let vid = jstr_to_string(&mut env, &id);
    let nm = jstr_to_string(&mut env, &new_name);
    let vp_path = rt().voiceprints_path.lock().unwrap().clone();
    let res = match voiceprints::rename_voiceprint(&vp_path, &vid, &nm) {
        Ok(s) => ok_json(&s),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeVpDelete<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
) -> jstring {
    let vid = jstr_to_string(&mut env, &id);
    let vp_path = rt().voiceprints_path.lock().unwrap().clone();
    let res = match voiceprints::delete_voiceprint(&vp_path, &vid) {
        Ok(()) => ok_json(&true),
        Err(e) => err_json(&e),
    };
    to_jstring(&env, &res)
}

// ================= Library & Folders JNI Bridge =================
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
pub extern "system" fn Java_com_irjavad_greenvoice_NativeEngine_nativeLibExtractSpeaker<'local>(
    mut env: JNIEnv<'local>,
    _cls: JClass<'local>,
    id: JString<'local>,
    speaker: JString<'local>,
    new_title: JString<'local>,
) -> jstring {
    let sid = jstr_to_string(&mut env, &id);
    let spk = jstr_to_string(&mut env, &speaker);
    let ttl = jstr_to_string(&mut env, &new_title);
    let res = match library::extract_speaker_as_new_session(&lib_root(), &sid, &spk, &ttl) {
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