use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

const INDEX_FILE: &str = "library_index.json";
const INBOX_DIR: &str = "_inbox";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryFolder {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub icon: String,
    pub color: String,
    pub hotword_profile: String,
    pub hotwords_extra: String,
    pub created_at: u64,
    pub updated_at: u64,
}

impl Default for LibraryFolder {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            slug: String::new(),
            icon: "📁".to_string(),
            color: "#22C55E".to_string(),
            hotword_profile: String::new(),
            hotwords_extra: String::new(),
            created_at: 0,
            updated_at: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LibraryFolderSummary {
    #[serde(flatten)]
    pub folder: LibraryFolder,
    pub session_count: usize,
    pub total_words: usize,
    pub dir_path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LibrarySessionMeta {
    pub id: String,
    pub folder_id: String,
    pub title: String,
    pub file_stem: String,
    pub source: String,
    pub lang: String,
    pub duration_sec: f64,
    pub word_count: usize,
    pub char_count: usize,
    pub has_srt: bool,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub notes: String,
    pub excerpt: String,
    pub created_at: u64,
    pub updated_at: u64,
}

impl Default for LibrarySessionMeta {
    fn default() -> Self {
        Self {
            id: String::new(),
            folder_id: String::new(),
            title: String::new(),
            file_stem: String::new(),
            source: "manual".to_string(),
            lang: "fa".to_string(),
            duration_sec: 0.0,
            word_count: 0,
            char_count: 0,
            has_srt: false,
            pinned: false,
            tags: Vec::new(),
            notes: String::new(),
            excerpt: String::new(),
            created_at: 0,
            updated_at: 0,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct LibrarySessionView {
    #[serde(flatten)]
    pub meta: LibrarySessionMeta,
    pub folder_name: String,
    pub folder_color: String,
    pub folder_icon: String,
    pub txt_path: String,
    pub srt_path: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LibrarySessionDetail {
    #[serde(flatten)]
    pub view: LibrarySessionView,
    pub transcript: String,
    pub srt: String,
    pub speakers: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchHit {
    pub session: LibrarySessionView,
    pub snippet: String,
    pub match_in: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
struct LibraryIndex {
    version: u32,
    folders: Vec<LibraryFolder>,
    sessions: Vec<LibrarySessionMeta>,
}

impl Default for LibraryIndex {
    fn default() -> Self {
        Self {
            version: 1,
            folders: Vec::new(),
            sessions: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct SaveSessionInput {
    pub folder_id: String,
    pub title: String,
    pub transcript: String,
    pub srt: String,
    pub source: String,
    pub lang: String,
    pub duration_sec: f64,
    pub tags: Vec<String>,
    pub notes: String,
}

impl Default for SaveSessionInput {
    fn default() -> Self {
        Self {
            folder_id: String::new(),
            title: String::new(),
            transcript: String::new(),
            srt: String::new(),
            source: "manual".to_string(),
            lang: "fa".to_string(),
            duration_sec: 0.0,
            tags: Vec::new(),
            notes: String::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct UpdateSessionInput {
    pub id: String,
    pub title: String,
    pub transcript: String,
    pub srt: Option<String>,
    pub tags: Vec<String>,
    pub notes: String,
    pub pinned: bool,
}

impl Default for UpdateSessionInput {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            transcript: String::new(),
            srt: None,
            tags: Vec::new(),
            notes: String::new(),
            pinned: false,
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

fn gen_id(prefix: &str) -> String {
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{}_{}", now_millis(), seq)
}

fn format_utc_stamp(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}")
}

/// Sanitize Persian/English folder or file names safely across Windows, macOS & Android
pub fn sanitize_fs_name(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let mut out: String = trimmed.chars().take(64).collect();
    out = out.trim_matches(|c: char| c.is_whitespace() || c == '.').to_string();
    let upper = out.to_ascii_uppercase();
    let reserved = matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
            | "COM1" | "COM2" | "COM3" | "COM4" | "COM5" | "COM6" | "COM7" | "COM8" | "COM9"
            | "LPT1" | "LPT2" | "LPT3" | "LPT4" | "LPT5" | "LPT6" | "LPT7" | "LPT8" | "LPT9"
    );
    if out.is_empty() || reserved {
        fallback.to_string()
    } else {
        out
    }
}

fn make_excerpt(text: &str) -> String {
    let collapsed: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let count = collapsed.chars().count();
    if count <= 170 {
        collapsed
    } else {
        let mut s: String = collapsed.chars().take(167).collect();
        s.push_str("...");
        s
    }
}

fn count_words(text: &str) -> usize {
    text.split_whitespace().count()
}

/// Extract unique speaker labels from `[label]:` lines in transcript or `[label]` in SRT
pub fn extract_speakers(transcript: &str, srt: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in transcript.lines() {
        let t = line.trim().trim_start_matches('\u{200F}').trim_start();
        if let Some(rest) = t.strip_prefix('[') {
            if let Some(end) = rest.find("]:") {
                let lbl = rest[..end].trim();
                if !lbl.is_empty() && lbl.chars().count() <= 40 && seen.insert(lbl.to_string()) {
                    out.push(lbl.to_string());
                }
            }
        }
    }
    if out.is_empty() && !srt.is_empty() {
        for line in srt.lines() {
            let t = line.trim().trim_start_matches('\u{200F}').trim_start();
            if let Some(rest) = t.strip_prefix('[') {
                if let Some(end) = rest.find(']') {
                    let lbl = rest[..end].trim();
                    if !lbl.is_empty() && lbl.chars().count() <= 40 && seen.insert(lbl.to_string()) {
                        out.push(lbl.to_string());
                    }
                }
            }
        }
    }
    out
}

fn load_index(root: &Path) -> LibraryIndex {
    let _ = fs::create_dir_all(root);
    let _ = fs::create_dir_all(root.join(INBOX_DIR));
    let p = root.join(INDEX_FILE);
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(idx) = serde_json::from_str::<LibraryIndex>(&raw) {
            return idx;
        }
    }
    LibraryIndex::default()
}

fn save_index(root: &Path, idx: &LibraryIndex) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| format!("ایجاد پوشه کتابخانه ممکن نشد: {e}"))?;
    let tmp = root.join("library_index.tmp");
    let final_p = root.join(INDEX_FILE);
    let json = serde_json::to_string_pretty(idx).map_err(|e| e.to_string())?;
    fs::write(&tmp, json).map_err(|e| format!("ذخیره فهرست کتابخانه ناموفق بود: {e}"))?;
    if final_p.exists() {
        let _ = fs::remove_file(&final_p);
    }
    fs::rename(&tmp, &final_p).map_err(|e| format!("ثبت نهایی فهرست کتابخانه ناموفق بود: {e}"))?;
    Ok(())
}

fn folder_dir_path(root: &Path, idx: &LibraryIndex, folder_id: &str) -> PathBuf {
    if folder_id.is_empty() {
        return root.join(INBOX_DIR);
    }
    idx.folders
        .iter()
        .find(|f| f.id == folder_id)
        .map(|f| root.join(&f.slug))
        .unwrap_or_else(|| root.join(INBOX_DIR))
}

fn unique_folder_slug(root: &Path, idx: &LibraryIndex, desired: &str, ignore_id: Option<&str>) -> String {
    let base = sanitize_fs_name(desired, "folder");
    let mut cand = if base == INBOX_DIR { format!("{base}_1") } else { base.clone() };
    let mut n = 2usize;
    while idx.folders.iter().any(|f| Some(f.id.as_str()) != ignore_id && f.slug.eq_ignore_ascii_case(&cand))
        || (root.join(&cand).exists()
            && !idx.folders.iter().any(|f| Some(f.id.as_str()) == ignore_id && f.slug == cand))
    {
        cand = format!("{base}_{n}");
        n += 1;
    }
    cand
}

fn unique_file_stem(dir: &Path, desired: &str, ignore_stem: Option<&str>) -> String {
    let base = sanitize_fs_name(desired, "session");
    let mut cand = base.clone();
    let mut n = 2usize;
    while Some(cand.as_str()) != ignore_stem
        && (dir.join(format!("{cand}.txt")).exists() || dir.join(format!("{cand}.srt")).exists())
    {
        cand = format!("{base}_{n}");
        n += 1;
    }
    cand
}

fn build_session_view(root: &Path, idx: &LibraryIndex, meta: &LibrarySessionMeta) -> LibrarySessionView {
    let (fname, fcolor, ficon, fdir) = if let Some(f) = idx.folders.iter().find(|x| x.id == meta.folder_id) {
        (f.name.clone(), f.color.clone(), f.icon.clone(), root.join(&f.slug))
    } else {
        ("عمومی (بدون پوشه)".to_string(), "#6B7280".to_string(), "📥".to_string(), root.join(INBOX_DIR))
    };
    let txt_p = fdir.join(format!("{}.txt", meta.file_stem));
    let srt_p = fdir.join(format!("{}.srt", meta.file_stem));
    LibrarySessionView {
        meta: meta.clone(),
        folder_name: fname,
        folder_color: fcolor,
        folder_icon: ficon,
        txt_path: txt_p.to_string_lossy().to_string(),
        srt_path: if meta.has_srt && srt_p.exists() {
            Some(srt_p.to_string_lossy().to_string())
        } else {
            None
        },
    }
}

pub fn list_folders(root: &Path) -> Vec<LibraryFolderSummary> {
    let idx = load_index(root);
    let mut out = Vec::with_capacity(idx.folders.len());
    for f in &idx.folders {
        let mut cnt = 0usize;
        let mut words = 0usize;
        for s in &idx.sessions {
            if s.folder_id == f.id {
                cnt += 1;
                words += s.word_count;
            }
        }
        out.push(LibraryFolderSummary {
            dir_path: root.join(&f.slug).to_string_lossy().to_string(),
            folder: f.clone(),
            session_count: cnt,
            total_words: words,
        });
    }
    out.sort_by(|a, b| b.folder.updated_at.cmp(&a.folder.updated_at));
    out
}

pub fn create_folder(
    root: &Path,
    name: &str,
    icon: &str,
    color: &str,
    hotword_profile: &str,
    hotwords_extra: &str,
) -> Result<LibraryFolderSummary, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("نام پوشه نمی‌تواند خالی باشد".to_string());
    }
    let mut idx = load_index(root);
    if idx.folders.iter().any(|f| f.name.trim() == clean_name) {
        return Err("پوشه‌ای با این نام از قبل وجود دارد".to_string());
    }

    let id = gen_id("fld");
    let slug = unique_folder_slug(root, &idx, clean_name, None);
    let dir = root.join(&slug);
    fs::create_dir_all(&dir).map_err(|e| format!("ساخت پوشه روی حافظه ممکن نشد: {e}"))?;

    let now = now_secs();
    let folder = LibraryFolder {
        id,
        name: clean_name.to_string(),
        slug,
        icon: if icon.trim().is_empty() { "📚".to_string() } else { icon.trim().to_string() },
        color: if color.trim().starts_with('#') { color.trim().to_string() } else { "#22C55E".to_string() },
        hotword_profile: hotword_profile.trim().to_string(),
        hotwords_extra: hotwords_extra.trim().to_string(),
        created_at: now,
        updated_at: now,
    };
    idx.folders.push(folder.clone());
    save_index(root, &idx)?;

    Ok(LibraryFolderSummary {
        folder,
        session_count: 0,
        total_words: 0,
        dir_path: dir.to_string_lossy().to_string(),
    })
}

pub fn update_folder(
    root: &Path,
    id: &str,
    name: &str,
    icon: &str,
    color: &str,
    hotword_profile: &str,
    hotwords_extra: &str,
) -> Result<LibraryFolderSummary, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("نام پوشه نمی‌تواند خالی باشد".to_string());
    }
    let mut idx = load_index(root);
    if idx.folders.iter().any(|f| f.id != id && f.name.trim() == clean_name) {
        return Err("پوشه دیگری با این نام وجود دارد".to_string());
    }

    let pos = idx
        .folders
        .iter()
        .position(|f| f.id == id)
        .ok_or_else(|| "پوشه مورد نظر پیدا نشد".to_string())?;

    let old_slug = idx.folders[pos].slug.clone();
    let old_name = idx.folders[pos].name.clone();
    let mut new_slug = old_slug.clone();

    if old_name != clean_name {
        let cand_slug = unique_folder_slug(root, &idx, clean_name, Some(id));
        let old_dir = root.join(&old_slug);
        let new_dir = root.join(&cand_slug);
        if old_dir.exists() && old_dir != new_dir {
            if fs::rename(&old_dir, &new_dir).is_ok() {
                new_slug = cand_slug;
            }
        } else if !new_dir.exists() && fs::create_dir_all(&new_dir).is_ok() {
            new_slug = cand_slug;
        }
    }

    {
        let f = &mut idx.folders[pos];
        f.name = clean_name.to_string();
        f.slug = new_slug;
        if !icon.trim().is_empty() {
            f.icon = icon.trim().to_string();
        }
        if color.trim().starts_with('#') {
            f.color = color.trim().to_string();
        }
        f.hotword_profile = hotword_profile.trim().to_string();
        f.hotwords_extra = hotwords_extra.trim().to_string();
        f.updated_at = now_secs();
    }

    let updated = idx.folders[pos].clone();
    let mut cnt = 0usize;
    let mut words = 0usize;
    for s in &idx.sessions {
        if s.folder_id == updated.id {
            cnt += 1;
            words += s.word_count;
        }
    }
    save_index(root, &idx)?;
    Ok(LibraryFolderSummary {
        dir_path: root.join(&updated.slug).to_string_lossy().to_string(),
        folder: updated,
        session_count: cnt,
        total_words: words,
    })
}

pub fn delete_folder(root: &Path, id: &str, delete_files: bool) -> Result<(), String> {
    let mut idx = load_index(root);
    let pos = idx
        .folders
        .iter()
        .position(|f| f.id == id)
        .ok_or_else(|| "پوشه مورد نظر پیدا نشد".to_string())?;
    let folder = idx.folders.remove(pos);
    let old_dir = root.join(&folder.slug);
    let inbox_dir = root.join(INBOX_DIR);
    let _ = fs::create_dir_all(&inbox_dir);

    if delete_files {
        idx.sessions.retain(|s| {
            if s.folder_id == id {
                let _ = fs::remove_file(old_dir.join(format!("{}.txt", s.file_stem)));
                let _ = fs::remove_file(old_dir.join(format!("{}.srt", s.file_stem)));
                false
            } else {
                true
            }
        });
        if old_dir.exists() {
            let _ = fs::remove_dir_all(&old_dir);
        }
    } else {
        for s in &mut idx.sessions {
            if s.folder_id == id {
                let new_stem = unique_file_stem(&inbox_dir, &s.title, None);
                let src_txt = old_dir.join(format!("{}.txt", s.file_stem));
                let dst_txt = inbox_dir.join(format!("{new_stem}.txt"));
                if src_txt.exists() {
                    if fs::rename(&src_txt, &dst_txt).is_err() {
                        let _ = fs::copy(&src_txt, &dst_txt);
                        let _ = fs::remove_file(&src_txt);
                    }
                }
                let src_srt = old_dir.join(format!("{}.srt", s.file_stem));
                let dst_srt = inbox_dir.join(format!("{new_stem}.srt"));
                if src_srt.exists() {
                    if fs::rename(&src_srt, &dst_srt).is_err() {
                        let _ = fs::copy(&src_srt, &dst_srt);
                        let _ = fs::remove_file(&src_srt);
                    }
                }
                s.folder_id.clear();
                s.file_stem = new_stem;
                s.updated_at = now_secs();
            }
        }
        if old_dir.exists() {
            let _ = fs::remove_dir(&old_dir);
        }
    }

    save_index(root, &idx)
}

pub fn save_session(root: &Path, input: SaveSessionInput) -> Result<LibrarySessionDetail, String> {
    if input.transcript.trim().is_empty() {
        return Err("متن جلسه خالی است".to_string());
    }
    let mut idx = load_index(root);
    let target_fid = if !input.folder_id.is_empty() && idx.folders.iter().any(|f| f.id == input.folder_id) {
        input.folder_id.clone()
    } else {
        String::new()
    };

    let dir = folder_dir_path(root, &idx, &target_fid);
    fs::create_dir_all(&dir).map_err(|e| format!("ایجاد پوشه مقصد ناموفق بود: {e}"))?;

    let now = now_secs();
    let title = if input.title.trim().is_empty() {
        format!("جلسه {}", format_utc_stamp(now))
    } else {
        input.title.trim().to_string()
    };
    let stem = unique_file_stem(&dir, &title, None);

    let txt_path = dir.join(format!("{stem}.txt"));
    fs::write(&txt_path, &input.transcript).map_err(|e| format!("خطا در ذخیره فایل متنی: {e}"))?;

    let has_srt = !input.srt.trim().is_empty();
    if has_srt {
        let srt_path = dir.join(format!("{stem}.srt"));
        let _ = fs::write(&srt_path, &input.srt);
    }

    let tags: Vec<String> = input
        .tags
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    let meta = LibrarySessionMeta {
        id: gen_id("ses"),
        folder_id: target_fid.clone(),
        title,
        file_stem: stem,
        source: if input.source.trim().is_empty() { "manual".to_string() } else { input.source.trim().to_string() },
        lang: if input.lang.trim().is_empty() { "fa".to_string() } else { input.lang.trim().to_string() },
        duration_sec: input.duration_sec.max(0.0),
        word_count: count_words(&input.transcript),
        char_count: input.transcript.chars().count(),
        has_srt,
        pinned: false,
        tags,
        notes: input.notes.trim().to_string(),
        excerpt: make_excerpt(&input.transcript),
        created_at: now,
        updated_at: now,
    };

    if let Some(f) = idx.folders.iter_mut().find(|f| f.id == target_fid) {
        f.updated_at = now;
    }
    idx.sessions.push(meta.clone());
    save_index(root, &idx)?;

    let view = build_session_view(root, &idx, &meta);
    let speakers = extract_speakers(&input.transcript, &input.srt);
    Ok(LibrarySessionDetail {
        view,
        transcript: input.transcript,
        srt: if has_srt { input.srt } else { String::new() },
        speakers,
    })
}

/// folder_filter:
/// - None or Some("__all__") => all sessions across all folders
/// - Some("") => inbox (uncategorized) sessions
/// - Some(folder_id) => sessions inside that folder
pub fn list_sessions(root: &Path, folder_filter: Option<&str>) -> Vec<LibrarySessionView> {
    let idx = load_index(root);
    let mut items: Vec<LibrarySessionView> = idx
        .sessions
        .iter()
        .filter(|s| match folder_filter {
            None | Some("__all__") => true,
            Some(fid) => s.folder_id == fid,
        })
        .map(|s| build_session_view(root, &idx, s))
        .collect();

    items.sort_by(|a, b| {
        b.meta
            .pinned
            .cmp(&a.meta.pinned)
            .then_with(|| b.meta.updated_at.cmp(&a.meta.updated_at))
    });
    items
}

pub fn get_session(root: &Path, id: &str) -> Result<LibrarySessionDetail, String> {
    let idx = load_index(root);
    let meta = idx
        .sessions
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| "جلسه مورد نظر پیدا نشد".to_string())?;
    let view = build_session_view(root, &idx, meta);
    let transcript = fs::read_to_string(&view.txt_path).unwrap_or_default();
    let srt = view
        .srt_path
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_default();
    let speakers = extract_speakers(&transcript, &srt);
    Ok(LibrarySessionDetail {
        view,
        transcript,
        srt,
        speakers,
    })
}

pub fn update_session(root: &Path, input: UpdateSessionInput) -> Result<LibrarySessionDetail, String> {
    let mut idx = load_index(root);
    let pos = idx
        .sessions
        .iter()
        .position(|s| s.id == input.id)
        .ok_or_else(|| "جلسه مورد نظر پیدا نشد".to_string())?;

    let folder_id = idx.sessions[pos].folder_id.clone();
    let dir = folder_dir_path(root, &idx, &folder_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let old_stem = idx.sessions[pos].file_stem.clone();
    let old_title = idx.sessions[pos].title.clone();
    let new_title = if input.title.trim().is_empty() {
        old_title.clone()
    } else {
        input.title.trim().to_string()
    };

    let mut new_stem = old_stem.clone();
    if new_title != old_title {
        let cand = unique_file_stem(&dir, &new_title, Some(&old_stem));
        let old_txt = dir.join(format!("{old_stem}.txt"));
        let new_txt = dir.join(format!("{cand}.txt"));
        if old_txt.exists() && old_txt != new_txt && fs::rename(&old_txt, &new_txt).is_ok() {
            let old_srt = dir.join(format!("{old_stem}.srt"));
            let new_srt = dir.join(format!("{cand}.srt"));
            if old_srt.exists() {
                let _ = fs::rename(&old_srt, &new_srt);
            }
            new_stem = cand;
        }
    }

    let txt_path = dir.join(format!("{new_stem}.txt"));
    fs::write(&txt_path, &input.transcript).map_err(|e| format!("ذخیره تغییرات متن ناموفق بود: {e}"))?;

    let srt_path = dir.join(format!("{new_stem}.srt"));
    let final_srt = if let Some(ref s) = input.srt {
        if s.trim().is_empty() {
            let _ = fs::remove_file(&srt_path);
            String::new()
        } else {
            let _ = fs::write(&srt_path, s);
            s.clone()
        }
    } else {
        fs::read_to_string(&srt_path).unwrap_or_default()
    };

    let now = now_secs();
    {
        let meta = &mut idx.sessions[pos];
        meta.title = new_title;
        meta.file_stem = new_stem;
        meta.word_count = count_words(&input.transcript);
        meta.char_count = input.transcript.chars().count();
        meta.has_srt = !final_srt.trim().is_empty();
        meta.pinned = input.pinned;
        meta.tags = input
            .tags
            .into_iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        meta.notes = input.notes.trim().to_string();
        meta.excerpt = make_excerpt(&input.transcript);
        meta.updated_at = now;
    }

    if let Some(f) = idx.folders.iter_mut().find(|f| f.id == folder_id) {
        f.updated_at = now;
    }
    let meta_clone = idx.sessions[pos].clone();
    save_index(root, &idx)?;

    let view = build_session_view(root, &idx, &meta_clone);
    let speakers = extract_speakers(&input.transcript, &final_srt);
    Ok(LibrarySessionDetail {
        view,
        transcript: input.transcript,
        srt: final_srt,
        speakers,
    })
}

pub fn move_session(root: &Path, id: &str, target_folder_id: &str) -> Result<LibrarySessionView, String> {
    let mut idx = load_index(root);
    let pos = idx
        .sessions
        .iter()
        .position(|s| s.id == id)
        .ok_or_else(|| "جلسه مورد نظر پیدا نشد".to_string())?;

    let valid_target = if target_folder_id.is_empty() {
        String::new()
    } else if idx.folders.iter().any(|f| f.id == target_folder_id) {
        target_folder_id.to_string()
    } else {
        return Err("پوشه مقصد پیدا نشد".to_string());
    };

    if idx.sessions[pos].folder_id == valid_target {
        let m = idx.sessions[pos].clone();
        return Ok(build_session_view(root, &idx, &m));
    }

    let old_dir = folder_dir_path(root, &idx, &idx.sessions[pos].folder_id);
    let new_dir = folder_dir_path(root, &idx, &valid_target);
    fs::create_dir_all(&new_dir).map_err(|e| e.to_string())?;

    let old_stem = idx.sessions[pos].file_stem.clone();
    let new_stem = unique_file_stem(&new_dir, &idx.sessions[pos].title, None);

    let src_txt = old_dir.join(format!("{old_stem}.txt"));
    let dst_txt = new_dir.join(format!("{new_stem}.txt"));
    if src_txt.exists() {
        if fs::rename(&src_txt, &dst_txt).is_err() {
            fs::copy(&src_txt, &dst_txt).map_err(|e| format!("انتقال فایل ناموفق بود: {e}"))?;
            let _ = fs::remove_file(&src_txt);
        }
    }

    let src_srt = old_dir.join(format!("{old_stem}.srt"));
    let dst_srt = new_dir.join(format!("{new_stem}.srt"));
    if src_srt.exists() {
        if fs::rename(&src_srt, &dst_srt).is_err() {
            let _ = fs::copy(&src_srt, &dst_srt);
            let _ = fs::remove_file(&src_srt);
        }
    }

    let now = now_secs();
    idx.sessions[pos].folder_id = valid_target.clone();
    idx.sessions[pos].file_stem = new_stem;
    idx.sessions[pos].updated_at = now;
    if let Some(f) = idx.folders.iter_mut().find(|f| f.id == valid_target) {
        f.updated_at = now;
    }

    let meta_clone = idx.sessions[pos].clone();
    save_index(root, &idx)?;
    Ok(build_session_view(root, &idx, &meta_clone))
}

pub fn delete_session(root: &Path, id: &str) -> Result<(), String> {
    let mut idx = load_index(root);
    let pos = idx
        .sessions
        .iter()
        .position(|s| s.id == id)
        .ok_or_else(|| "جلسه مورد نظر پیدا نشد".to_string())?;
    let meta = idx.sessions.remove(pos);
    let dir = folder_dir_path(root, &idx, &meta.folder_id);
    let _ = fs::remove_file(dir.join(format!("{}.txt", meta.file_stem)));
    let _ = fs::remove_file(dir.join(format!("{}.srt", meta.file_stem)));
    save_index(root, &idx)
}

/// One-click collision-safe speaker rename across both transcript (.txt) and subtitles (.srt)
pub fn rename_speakers(
    root: &Path,
    id: &str,
    mappings: &[(String, String)],
) -> Result<LibrarySessionDetail, String> {
    let detail = get_session(root, id)?;
    let valid_pairs: Vec<(String, String)> = mappings
        .iter()
        .filter_map(|(old, new)| {
            let o = old.trim();
            let n = new.trim();
            if !o.is_empty() && !n.is_empty() && o != n {
                Some((o.to_string(), n.to_string()))
            } else {
                None
            }
        })
        .collect();

    if valid_pairs.is_empty() {
        return Ok(detail);
    }

    let apply = |src: &str| -> String {
        let mut s = src.to_string();
        for (i, (old, _)) in valid_pairs.iter().enumerate() {
            let needle = format!("[{old}]");
            let token = format!("__GV_SPK_TMP_{i}__");
            s = s.replace(&needle, &token);
        }
        for (i, (_, new)) in valid_pairs.iter().enumerate() {
            let token = format!("__GV_SPK_TMP_{i}__");
            let repl = format!("[{new}]");
            s = s.replace(&token, &repl);
        }
        s
    };

    let new_txt = apply(&detail.transcript);
    let new_srt = if detail.srt.is_empty() {
        None
    } else {
        Some(apply(&detail.srt))
    };

    update_session(
        root,
        UpdateSessionInput {
            id: id.to_string(),
            title: detail.view.meta.title,
            transcript: new_txt,
            srt: new_srt,
            tags: detail.view.meta.tags,
            notes: detail.view.meta.notes,
            pinned: detail.view.meta.pinned,
        },
    )
}

fn build_snippet(text: &str, query_lower: &str) -> String {
    let lower = text.to_lowercase();
    if let Some(byte_pos) = lower.find(query_lower) {
        let char_pos = lower[..byte_pos].chars().count();
        let chars: Vec<char> = text.chars().collect();
        let start = char_pos.saturating_sub(42);
        let end = (char_pos + query_lower.chars().count() + 85).min(chars.len());
        let mut out = String::new();
        if start > 0 {
            out.push_str("...");
        }
        out.extend(&chars[start..end]);
        if end < chars.len() {
            out.push_str("...");
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        make_excerpt(text)
    }
}

pub fn search_sessions(root: &Path, query: &str) -> Vec<SearchHit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let idx = load_index(root);
    let mut hits = Vec::new();

    for meta in &idx.sessions {
        let view = build_session_view(root, &idx, meta);
        if meta.title.to_lowercase().contains(&q) {
            hits.push(SearchHit {
                snippet: meta.excerpt.clone(),
                session: view,
                match_in: "title".to_string(),
            });
            continue;
        }
        if meta.tags.iter().any(|t| t.to_lowercase().contains(&q))
            || meta.notes.to_lowercase().contains(&q)
        {
            hits.push(SearchHit {
                snippet: if !meta.notes.is_empty() { meta.notes.clone() } else { meta.excerpt.clone() },
                session: view,
                match_in: "tag".to_string(),
            });
            continue;
        }
        if let Ok(body) = fs::read_to_string(&view.txt_path) {
            if body.to_lowercase().contains(&q) {
                hits.push(SearchHit {
                    snippet: build_snippet(&body, &q),
                    session: view,
                    match_in: "transcript".to_string(),
                });
            }
        }
    }

    hits.sort_by(|a, b| {
        let rank = |m: &str| match m {
            "title" => 0,
            "tag" => 1,
            _ => 2,
        };
        rank(&a.match_in)
            .cmp(&rank(&b.match_in))
            .then_with(|| b.session.meta.updated_at.cmp(&a.session.meta.updated_at))
    });
    hits
}

/// Merge multiple sessions into a single formatted Markdown (.md) or plain text (.txt) booklet
pub fn merge_sessions(root: &Path, session_ids: &[String], format: &str) -> Result<String, String> {
    if session_ids.is_empty() {
        return Err("حداقل یک جلسه برای ادغام انتخاب کنید".to_string());
    }
    let is_md = format.eq_ignore_ascii_case("md") || format.eq_ignore_ascii_case("markdown");
    let mut out = String::new();
    let mut count = 0usize;

    for sid in session_ids {
        let d = match get_session(root, sid) {
            Ok(x) => x,
            Err(_) => continue,
        };
        count += 1;
        let date_str = format_utc_stamp(d.view.meta.created_at);
        if is_md {
            if !out.is_empty() {
                out.push_str("\n\n---\n\n");
            }
            out.push_str(&format!(
                "## {}. {}\n*پوشه: {} · تاریخ: {} · {} کلمه*\n\n{}",
                count,
                d.view.meta.title,
                d.view.folder_name,
                date_str,
                d.view.meta.word_count,
                d.transcript.trim()
            ));
        } else {
            if !out.is_empty() {
                out.push_str("\n\n========================================\n\n");
            }
            out.push_str(&format!(
                "{}. {} ({} | {})\n\n{}",
                count,
                d.view.meta.title,
                d.view.folder_name,
                date_str,
                d.transcript.trim()
            ));
        }
    }

    if count == 0 {
        return Err("هیچ جلسه‌ای برای ادغام پیدا نشد".to_string());
    }
    Ok(out)
}


/// Extract only lines & SRT cues spoken by `speaker` (strips `[speaker]:` prefix for clean notes)
pub fn filter_by_speaker(transcript: &str, srt: &str, speaker: &str) -> (String, String) {
    let target = speaker.trim();
    if target.is_empty() {
        return (String::new(), String::new());
    }
    let needle_colon = format!("[{target}]:");
    let needle_bracket = format!("[{target}]");

    let mut out_lines: Vec<String> = Vec::new();
    let mut active = false;
    for raw in transcript.lines() {
        let t = raw.trim().trim_start_matches('\u{200F}').trim_start();
        if t.starts_with('[') && t.contains("]:") {
            if let Some(rest) = t.strip_prefix(&needle_colon) {
                active = true;
                let cleaned = rest.trim();
                if !cleaned.is_empty() {
                    out_lines.push(cleaned.to_string());
                }
            } else {
                active = false;
            }
        } else if active {
            if !t.is_empty() {
                out_lines.push(t.to_string());
            }
        }
    }

    let mut out_srt = String::new();
    if !srt.trim().is_empty() {
        let mut idx = 1usize;
        for block in srt.split("\n\n") {
            let lines: Vec<&str> = block.lines().collect();
            if lines.len() < 3 {
                continue;
            }
            let body_joined = lines[2..].join("\n");
            let first_body = lines[2].trim().trim_start_matches('\u{200F}').trim_start();
            if first_body.starts_with(&needle_bracket) {
                let clean_body = body_joined
                    .replacen(&needle_colon, "", 1)
                    .replacen(&needle_bracket, "", 1);
                let clean_body = clean_body.trim();
                if !clean_body.is_empty() {
                    out_srt.push_str(&format!("{idx}\n{}\n{clean_body}\n\n", lines[1]));
                    idx += 1;
                }
            }
        }
    }

    (out_lines.join("\n\n"), out_srt)
}

/// Create a new clean session in the same folder containing ONLY the chosen speaker's lines
pub fn extract_speaker_as_new_session(
    root: &Path,
    source_session_id: &str,
    speaker: &str,
    new_title: &str,
) -> Result<LibrarySessionDetail, String> {
    let src = get_session(root, source_session_id)?;
    let (filtered_txt, filtered_srt) = filter_by_speaker(&src.transcript, &src.srt, speaker);
    if filtered_txt.trim().is_empty() {
        return Err(format!("متنی برای «{speaker}» در این جلسه پیدا نشد"));
    }
    let title = if new_title.trim().is_empty() {
        format!("{} — فقط {}", src.view.meta.title, speaker.trim())
    } else {
        new_title.trim().to_string()
    };
    let mut tags = src.view.meta.tags.clone();
    let spk_tag = speaker.trim().to_string();
    if !tags.iter().any(|t| t == &spk_tag) {
        tags.push(spk_tag);
    }
    save_session(
        root,
        SaveSessionInput {
            folder_id: src.view.meta.folder_id,
            title,
            transcript: filtered_txt,
            srt: filtered_srt,
            source: src.view.meta.source,
            lang: src.view.meta.lang,
            duration_sec: src.view.meta.duration_sec,
            tags,
            notes: format!("استخراج‌شده فقط از صحبت‌های {}", speaker.trim()),
        },
    )
}

#[cfg(test)]
mod lib_tests {
    use super::*;

    #[test]
    fn library_full_crud_search_rename_merge() {
        let root = std::env::temp_dir().join(format!("gv_lib_test_{}", now_millis()));
        let _ = fs::remove_dir_all(&root);

        let f1 = create_folder(&root, "اقتصاد کلان", "📚", "#22C55E", "عمومی", "تورم، GDP").unwrap();
        let f2 = create_folder(&root, "جلسات تیم", "💼", "#2563EB", "", "").unwrap();

        let s1 = save_session(
            &root,
            SaveSessionInput {
                folder_id: f1.folder.id.clone(),
                title: "جلسه اول".to_string(),
                transcript: "[گوینده 1]: سلام امروز درباره تورم صحبت می‌کنیم.\n[گوینده 2]: ممنون استاد.".to_string(),
                srt: "1\n00:00:00,000 --> 00:00:03,000\n\u{200F}[گوینده 1] سلام امروز درباره تورم صحبت می‌کنیم.\n\n".to_string(),
                source: "file".to_string(),
                lang: "fa".to_string(),
                duration_sec: 120.0,
                tags: vec!["امتحان".to_string()],
                notes: "مبحث فصل اول".to_string(),
            },
        )
        .unwrap();

        assert_eq!(s1.speakers, vec!["گوینده 1", "گوینده 2"]);
        assert!(Path::new(&s1.view.txt_path).exists());

        // Rename speakers (including swap safety!)
        let renamed = rename_speakers(
            &root,
            &s1.view.meta.id,
            &[
                ("گوینده 1".to_string(), "استاد".to_string()),
                ("گوینده 2".to_string(), "دانشجو".to_string()),
            ],
        )
        .unwrap();
        assert!(renamed.transcript.contains("[استاد]:"));
        assert!(renamed.srt.contains("[استاد]"));
        assert_eq!(renamed.speakers, vec!["استاد", "دانشجو"]);

        // Global offline search
        let hits = search_sessions(&root, "تورم");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].match_in, "transcript");

        // Move session to folder 2
        let moved = move_session(&root, &s1.view.meta.id, &f2.folder.id).unwrap();
        assert_eq!(moved.meta.folder_id, f2.folder.id);
        assert!(Path::new(&moved.txt_path).exists());

        // Merge booklet
        let md = merge_sessions(&root, &[s1.view.meta.id.clone()], "md").unwrap();
        assert!(md.contains("## 1. جلسه اول"));

        // Safe delete folder (move sessions to inbox)
        delete_folder(&root, &f2.folder.id, false).unwrap();
        let inbox = list_sessions(&root, Some(""));
        assert_eq!(inbox.len(), 1);

        // Delete session
        delete_session(&root, &s1.view.meta.id).unwrap();
        assert!(list_sessions(&root, None).is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}