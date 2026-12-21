use crate::clipboard;
use crate::config::{Paths, Settings};
use crate::crypto::{load_or_create_key, Cipher};
use crate::highlight;
use crate::hotkey::{parse_hotkey, spawn_hotkeys, HotkeyService, HotkeySpec};
use crate::platform;
use crate::storage::{meta_parts_lang, ClipItem, ListQuery, Repo};
use crate::{AppTray, AppWindow, EmojiRow, ItemGroupView, ItemView, Palette};
use serde::Deserialize;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel, Weak};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PAGE_MAIN: i32 = 0;
const PAGE_EMOJI: i32 = 1;
const PAGE_SETTINGS: i32 = 2;

static WINDOW_VISIBLE: AtomicBool = AtomicBool::new(false);
static DEV_MODE: AtomicBool = AtomicBool::new(false);
static THUMB_RENDER_SCHEDULED: AtomicBool = AtomicBool::new(false);
static LIST_LOADING_MORE: AtomicBool = AtomicBool::new(false);

pub fn enable_dev_mode() {
    DEV_MODE.store(true, Ordering::SeqCst);
}

fn dev_mode() -> bool {
    DEV_MODE.load(Ordering::SeqCst)
}
static DIALOG_OPEN: AtomicBool = AtomicBool::new(false);
static UPDATE_CHECKING: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TRAY_HANDLE: RefCell<Option<AppTray>> = RefCell::new(None);
    /// slint::Image is not Send, so cache the ready-to-draw handles on the UI thread.
    /// Build each one once from thumb_cache pixels; cloning an Image is cheap.
    static THUMB_VIEW_CACHE: RefCell<HashMap<i64, Image>> = RefCell::new(HashMap::new());
}

fn clear_thumb_view_cache() {
    THUMB_VIEW_CACHE.with(|cache| cache.borrow_mut().clear());
}

fn set_tray_gray(gray: bool) {
    TRAY_HANDLE.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref() {
            tray.set_gray(gray);
        }
    });
}

fn sync_tray_visible(show: bool) {
    TRAY_HANDLE.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref() {
            let r = if show { tray.show() } else { tray.hide() };
            if let Err(e) = r {
                eprintln!("tray visibility: {e}");
            }
        }
    });
}

fn apply_auto_start(enabled: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    if enabled {
        if let Ok(exe) = std::env::current_exe() {
            let val = format!("\"{}\"", exe.display());
            let r = std::process::Command::new("reg")
                .args([
                    "add", key, "/v", "Arpeggio", "/t", "REG_SZ", "/d", &val, "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            if let Err(e) = r {
                eprintln!("auto-start add: {e}");
            }
        }
    } else {
        let r = std::process::Command::new("reg")
            .args(["delete", key, "/v", "Arpeggio", "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if let Err(e) = r {
            eprintln!("auto-start delete: {e}");
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct EmojiEntry {
    ch: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    k: String,
    #[serde(default)]
    c: usize,
    #[serde(default)]
    skins: Vec<String>,
}

#[derive(Deserialize)]
struct EmojiData {
    cats: Vec<String>,
    entries: Vec<EmojiEntry>,
}

#[derive(Clone)]
struct ThumbJob {
    id: i64,
    path: String,
    persist: bool,
}

pub struct State {
    pub paths: Paths,
    pub settings: Settings,
    pub repo: Arc<Mutex<Repo>>,
    pub items: Vec<ClipItem>,
    pub total: i64,
    pub selected_id: i64,
    pub filter: usize,
    pub keyword: String,
    pub emoji_keyword: String,
    pub page: i32,
    pub topmost: bool,
    pub prev_hwnd: isize,
    pub hotkeys: Option<HotkeyService>,
    pub thumb_cache: HashMap<i64, (u32, u32, Vec<u8>)>,
    pub thumb_pending: HashSet<i64>,
    pub thumb_failed: HashSet<i64>,
    pub thumb_order: VecDeque<i64>,
    pub thumb_tx: Option<std::sync::mpsc::Sender<ThumbJob>>,
    pub emoji: Vec<EmojiEntry>,
    pub emoji_cats: Vec<String>,
    pub emoji_cat: usize,
    pub emoji_skin: usize,
    pub list_page: usize,
    pub multi: Vec<i64>,
    pub context_id: i64,
    pub note_id: i64,
    pub pending_action: String,
    pub pending_delete: Vec<i64>,
    pub drag_start: Option<((i32, i32), (i32, i32))>,
    pub last_window_pos: Option<(i32, i32)>,
    pub last_space_at: Option<Instant>,
    pub space_token: u64,
    pub click_token: u64,
    pub skip_next_show_reset: bool,
    pub item_geom: HashMap<i64, (f32, f32)>,
    pub enter_anim: bool,
    pub enter_done: bool,
}

fn filter_kind(filter: usize) -> (String, bool) {
    match filter {
        1 => (String::new(), true),
        2 => ("text".into(), false),
        3 => ("image".into(), false),
        4 => ("file".into(), false),
        5 => ("link".into(), false),
        6 => ("code".into(), false),
        _ => (String::new(), false),
    }
}

fn image_from_rgba(w: u32, h: u32, rgba: &[u8]) -> Image {
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w, h);
    buf.make_mut_bytes().copy_from_slice(rgba);
    Image::from_rgba8(buf)
}

fn looks_like_svg(data: &[u8]) -> bool {
    let head = &data[..data.len().min(4096)];
    String::from_utf8_lossy(head)
        .to_ascii_lowercase()
        .contains("<svg")
}

/// 用 resvg 解析并栅格化 SVG。SVG 是矢量图，不能交给 image crate。
fn decode_svg_rgba(data: &[u8], max: u32) -> Option<(u32, u32, Vec<u8>)> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(data, &opt).ok()?;
    let size = tree.size().to_int_size();
    let (sw, sh) = (size.width().max(1), size.height().max(1));
    let scale = (max as f32 / sw.max(sh) as f32).min(1.0);
    let w = ((sw as f32 * scale).round() as u32).max(1);
    let h = ((sh as f32 * scale).round() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia 是预乘 alpha，Slint 的 Rgba8Pixel 需要直通 alpha。
    let mut raw = pixmap.take();
    for px in raw.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            px[0] = ((px[0] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[1] = ((px[1] as u32 * 255 + a / 2) / a).min(255) as u8;
            px[2] = ((px[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
    Some((w, h, raw))
}

/// 读取任意受支持的位图（按内容嗅探，不依赖扩展名）；SVG 走 resvg。
fn decode_image_rgba(data: &[u8], max: u32) -> Option<(u32, u32, Vec<u8>)> {
    if looks_like_svg(data) {
        return decode_svg_rgba(data, max);
    }
    let img = image::load_from_memory(data).ok()?;
    let (iw, ih) = image::GenericImageView::dimensions(&img);
    // 小图不放大：之前 max=900 的详情预览会把小图放大成模糊的 900px 大图，既慢又失真。
    let small = if iw > max.max(1) || ih > max.max(1) {
        img.thumbnail(max.max(1), max.max(1))
    } else {
        img
    }
    .to_rgba8();
    let (w, h) = (small.width(), small.height());
    if w == 0 || h == 0 {
        return None;
    }
    Some((w, h, small.as_raw().clone()))
}

fn image_from_png(data: &[u8], max: u32) -> Option<Image> {
    let (w, h, raw) = decode_image_rgba(data, max)?;
    Some(image_from_rgba(w, h, &raw))
}

fn is_image_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        ".png", ".jpg", ".jpeg", ".gif", ".bmp", ".webp", ".ico", ".svg",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext))
}

const THUMB_CACHE_MAX: usize = 160;

/// 解码缩略图：优先读持久化的 {hash}.thumb.png，缺失时回退原图。
/// 仅对程序管理的图片文件写 sidecar，避免污染用户外部文件。
fn load_thumb_pixels(path: &str, persist_sidecar: bool) -> Option<(u32, u32, Vec<u8>)> {
    let p = std::path::Path::new(path);
    let thumb_path = p.with_extension("thumb.png");
    let (mut from_thumb, mut decoded) = (false, None);
    if let Ok(bytes) = std::fs::read(&thumb_path) {
        if let Some(v) = decode_image_rgba(&bytes, 280) {
            decoded = Some(v);
            from_thumb = true;
        }
    }
    let (w, h, raw) = match decoded {
        Some(v) => v,
        None => decode_image_rgba(&std::fs::read(p).ok()?, 280)?,
    };
    if persist_sidecar && !from_thumb {
        let _ = image::save_buffer(&thumb_path, &raw, w, h, image::ColorType::Rgba8);
    }
    Some((w, h, raw))
}

fn cache_put_thumb(
    cache: &mut HashMap<i64, (u32, u32, Vec<u8>)>,
    order: &mut VecDeque<i64>,
    id: i64,
    value: (u32, u32, Vec<u8>),
) {
    if cache.contains_key(&id) {
        if let Some(pos) = order.iter().position(|x| *x == id) {
            order.remove(pos);
        }
    }
    cache.insert(id, value);
    order.push_back(id);
    while cache.len() > THUMB_CACHE_MAX {
        let Some(old) = order.pop_front() else { break };
        cache.remove(&old);
    }
}

fn cache_put_thumb_state(s: &mut State, id: i64, value: (u32, u32, Vec<u8>)) {
    cache_put_thumb(&mut s.thumb_cache, &mut s.thumb_order, id, value);
}

fn spawn_thumb_worker(
    rx: std::sync::mpsc::Receiver<ThumbJob>,
    weak: Weak<AppWindow>,
    st: Arc<Mutex<State>>,
) {
    std::thread::spawn(move || {
        platform::lower_current_thread_priority();
        while let Ok(first) = rx.recv() {
            let mut jobs = vec![first];
            while jobs.len() < 4 {
                match rx.try_recv() {
                    Ok(j) => jobs.push(j),
                    Err(_) => break,
                }
            }
            let mut results = Vec::new();
            let mut failed = Vec::new();
            // 一批最多 4 张图，并行解码（均继承 worker 的 BelowNormal 优先级）。
            std::thread::scope(|scope| {
                let handles: Vec<_> = jobs
                    .iter()
                    .map(|job| {
                        let path = job.path.as_str();
                        let persist = job.persist;
                        scope.spawn(move || load_thumb_pixels(path, persist))
                    })
                    .collect();
                for (job, handle) in jobs.iter().zip(handles) {
                    match handle.join() {
                        Ok(Some(v)) => results.push((job.id, v)),
                        _ => failed.push(job.id),
                    }
                }
            });
            if !results.is_empty() {
                let mut s = st.lock().unwrap();
                for job in &jobs {
                    s.thumb_pending.remove(&job.id);
                }
                for id in failed {
                    s.thumb_failed.insert(id);
                }
                for (id, v) in results {
                    cache_put_thumb_state(&mut s, id, v);
                }
                drop(s);
                // 一批解码完成恰好已经有一次待处理的 UI 刷新时，不重复排队。
                if !THUMB_RENDER_SCHEDULED.swap(true, Ordering::AcqRel) {
                    let weak2 = weak.clone();
                    let st2 = st.clone();
                    if slint::invoke_from_event_loop(move || {
                        THUMB_RENDER_SCHEDULED.store(false, Ordering::Release);
                        if let Some(ui) = weak2.upgrade() {
                            render_items(&ui, &st2);
                        }
                    })
                    .is_err()
                    {
                        THUMB_RENDER_SCHEDULED.store(false, Ordering::Release);
                    }
                }
            } else {
                let mut s = st.lock().unwrap();
                for job in &jobs {
                    s.thumb_pending.remove(&job.id);
                }
                for id in failed {
                    s.thumb_failed.insert(id);
                }
            }
        }
    });
}

fn make_view(
    it: &ClipItem,
    cache: &HashMap<i64, Image>,
    allow_thumb: bool,
    multi_selected: bool,
    group_kind: &str,
    lang: &str,
    enter_anim: bool,
    enter_delay: i32,
) -> ItemView {
    let parts = meta_parts_lang(it, lang);
    let meta = parts.join(" · ");
    let meta_short = if parts.len() >= 2 {
        format!("{} · {}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        meta.clone()
    };
    let preview = if !it.note.is_empty() {
        it.note.clone()
    } else if it.preview.is_empty() {
        crate::i18n::tr(lang, "(空)")
    } else {
        it.preview.clone()
    };
    // 连续文本/代码的紧凑行组只有固定 52px：把换行压成空格，避免多行预览溢出重叠。
    let preview = if group_kind == "text" {
        preview.replace(['\n', '\r'], " ")
    } else {
        preview
    };
    let is_image = it.kind == "image";
    let has_thumb = is_image || (it.kind == "file" && cache.contains_key(&it.id));
    let row_height = match group_kind {
        "image" => 138.0,
        "text" => 52.0,
        _ => {
            if has_thumb {
                138.0
            } else {
                86.0
            }
        }
    };
    let thumb = if has_thumb && allow_thumb {
        cache.get(&it.id).cloned().unwrap_or_default()
    } else {
        Image::default()
    };
    ItemView {
        id: it.id as i32,
        kind: it.kind.clone().into(),
        meta: meta.into(),
        preview: preview.into(),
        multi_selected,
        favorite: it.favorite,
        pinned: it.pinned,
        is_image,
        image_thumb: has_thumb,
        is_file: it.kind == "file",
        is_link: it.kind == "link",
        has_note: !it.note.is_empty(),
        thumb,
        row_height,
        card_width: 108.0,
        group_kind: group_kind.to_string().into(),
        meta_short: meta_short.into(),
        enter_anim,
        enter_delay,
    }
}

fn compute_group_kinds(items: &[ClipItem]) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = vec!["single"; items.len()];
    let mut i = 0;
    while i < items.len() {
        let kind = items[i].kind.as_str();
        let mut j = i + 1;
        while j < items.len() && items[j].kind == kind {
            j += 1;
        }
        if j - i >= 2 {
            match kind {
                "image" => {
                    for k in i..j {
                        out[k] = "image";
                    }
                }
                "text" | "code" => {
                    for k in i..j {
                        out[k] = "text";
                    }
                }
                _ => {}
            }
        }
        i = j;
    }
    out
}

fn image_grid_layout(n: usize) -> (usize, f32) {
    const AVAIL: f32 = 678.0;
    const GAP: f32 = 8.0;
    let mut best = (n.clamp(1, 6), 108.0f32);
    let mut best_score = f32::MAX;
    for cols in 2..=10usize {
        let card_w = (AVAIL - GAP * (cols - 1) as f32) / cols as f32;
        if !(76.0..=180.0).contains(&card_w) {
            continue;
        }
        let rows = (n + cols - 1) / cols;
        let empty = rows * cols - n;
        let score = (card_w - 118.0).abs() / 118.0 + empty as f32 * 0.35;
        if score < best_score {
            best_score = score;
            best = (cols, card_w);
        }
    }
    best
}

fn render_items(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let mut s = st.lock().unwrap();
    let lang = s.settings.language.clone();
    let enter_anim = s.enter_anim;
    s.enter_anim = false;
    let items_for_views = s.items.clone();
    let group_kinds = compute_group_kinds(&items_for_views);
    let mut views = Vec::with_capacity(items_for_views.len());
    // 单图片文件：读取解密后的文件路径并生成缩略图（每轮最多 4 个，避免首屏解密放大）
    if std::env::var("ARPEGGIO_NO_THUMBS")
        .map(|v| v.is_empty())
        .unwrap_or(true)
    {
        let mut file_budget = 4usize;
        for it in &items_for_views {
            if file_budget == 0 {
                break;
            }
            if it.kind != "file" || s.thumb_cache.contains_key(&it.id) {
                continue;
            }
            let names: Vec<&str> = it.preview.lines().collect();
            if names.len() != 1 || !is_image_file_name(names[0]) {
                continue;
            }
            let repo = s.repo.clone();
            let content = repo.lock().unwrap().get_content(it.id).map(|x| x.1).ok();
            if let Some(data) = content {
                if let Ok(text) = String::from_utf8(data) {
                    if let Some(path) = text.lines().next() {
                        if let Some(v) = load_thumb_pixels(path.trim(), false) {
                            cache_put_thumb_state(&mut s, it.id, v);
                            file_budget -= 1;
                        }
                    }
                }
            }
        }
    }
    let views = THUMB_VIEW_CACHE.with(|cache| {
        let mut view_cache = cache.borrow_mut();
        view_cache.retain(|id, _| s.thumb_cache.contains_key(id));
        for (id, (w, h, raw)) in &s.thumb_cache {
            view_cache
                .entry(*id)
                .or_insert_with(|| image_from_rgba(*w, *h, raw));
        }
        for (idx, it) in items_for_views.iter().enumerate() {
            let mut allow = s.thumb_cache.contains_key(&it.id);
            if it.kind == "image" && !allow {
                // 只为当前实例管理的图片目录写 sidecar；数据库里可能引用外部的历史图片路径。
                let persist =
                    std::path::Path::new(&it.image_path).parent() == Some(s.paths.images.as_path());
                let sidecar = std::path::Path::new(&it.image_path).with_extension("thumb.png");
                if persist && sidecar.exists() {
                    if let Some(v) = load_thumb_pixels(&it.image_path, true) {
                        cache_put_thumb_state(&mut s, it.id, v);
                        if let Some((w, h, raw)) = s.thumb_cache.get(&it.id) {
                            view_cache.insert(it.id, image_from_rgba(*w, *h, raw));
                        }
                        allow = true;
                    }
                }
                if !allow && !s.thumb_failed.contains(&it.id) && !s.thumb_pending.contains(&it.id) {
                    s.thumb_pending.insert(it.id);
                    if let Some(tx) = &s.thumb_tx {
                        let _ = tx.send(ThumbJob {
                            id: it.id,
                            path: it.image_path.clone(),
                            persist,
                        });
                    }
                }
            }
            let ms = s.multi.contains(&it.id);
            views.push(make_view(
                it,
                &view_cache,
                allow,
                ms,
                group_kinds[idx],
                &lang,
                enter_anim,
                if enter_anim {
                    (idx.min(20) * 18) as i32
                } else {
                    0
                },
            ));
        }
        view_cache.retain(|id, _| s.thumb_cache.contains_key(id));
        views
    });
    let total = s.total;
    let selected = s.selected_id;
    // 旧版 displaySelectedCount：多选时显示 multi 数量，否则有 active 选中项时视为 1 条。
    let selected_count = if !s.multi.is_empty() {
        s.multi.len() as i32
    } else if selected > 0 {
        1
    } else {
        0
    };
    // 首页分组：连续同 kind 的文本/代码、图片分别合并进一个 group card。
    let mut groups: Vec<ItemGroupView> = Vec::new();
    let mut gi = 0usize;
    while gi < views.len() {
        let gk = group_kinds[gi];
        let gj = if gk == "single" {
            gi + 1
        } else {
            let mut j = gi + 1;
            while j < views.len()
                && group_kinds[j] == gk
                && items_for_views[j].kind == items_for_views[gi].kind
            {
                j += 1;
            }
            j
        };
        let n = gj - gi;
        let kind = match gk {
            "single" => "single",
            "image" => "images",
            _ => "texts",
        };
        let (cols, card_w) = if kind == "images" {
            image_grid_layout(n)
        } else {
            (1, 108.0f32)
        };
        let height = match kind {
            "texts" => n as f32 * 52.0,
            "images" => {
                let rows = (n + cols - 1) / cols;
                let ch = card_w + 30.0;
                rows as f32 * ch + rows.saturating_sub(1) as f32 * 8.0
            }
            _ => views[gi].row_height,
        };
        let mut group_items = views[gi..gj].to_vec();
        if kind == "images" {
            for it in &mut group_items {
                it.card_width = card_w;
            }
        }
        groups.push(ItemGroupView {
            kind: kind.into(),
            height,
            cols: cols as i32,
            card_width: card_w,
            items: ModelRc::new(VecModel::from(group_items)),
        });
        gi = gj;
    }
    // 键盘选择滚动所需的几何信息（新分组容器下不再依赖 Slint callback）。
    let mut geom: HashMap<i64, (f32, f32)> = HashMap::new();
    let mut gy: f32 = 8.0;
    for g in &groups {
        let n = g.items.row_count();
        match g.kind.as_str() {
            "texts" => {
                for k in 0..n {
                    if let Some(it) = g.items.row_data(k) {
                        geom.insert(it.id as i64, (gy + k as f32 * 52.0, 52.0));
                    }
                }
                gy += n as f32 * 52.0 + 8.0;
            }
            "images" => {
                let cols = (g.cols.max(1)) as usize;
                let ch = g.card_width + 30.0;
                for k in 0..n {
                    if let Some(it) = g.items.row_data(k) {
                        geom.insert(it.id as i64, (gy + (k / cols) as f32 * (ch + 8.0), ch));
                    }
                }
                let rows = (n + cols - 1) / cols;
                gy += rows as f32 * ch + rows.saturating_sub(1) as f32 * 8.0 + 8.0;
            }
            _ => {
                if let Some(it) = g.items.row_data(0) {
                    geom.insert(it.id as i64, (gy, g.height));
                }
                gy += g.height + 8.0;
            }
        }
    }
    drop(s);
    st.lock().unwrap().item_geom = geom;
    ui.set_items(ModelRc::new(VecModel::from(views)));
    ui.set_groups(ModelRc::new(VecModel::from(groups)));
    ui.set_total(total.min(i32::MAX as i64) as i32);
    ui.set_selected_id(selected.min(i32::MAX as i64) as i32);
    ui.set_selected_count(selected_count);
    ui.set_loading(false);
}

fn reload(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (filter, keyword) = {
        let s = st.lock().unwrap();
        (s.filter, s.keyword.clone())
    };
    let (kind, favorite) = filter_kind(filter);
    let q = ListQuery {
        keyword,
        kind,
        favorite,
        limit: 20,
        offset: 0,
    };
    let result = {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        repo.list(&q)
    };
    let res = match result {
        Ok(r) => r,
        Err(e) => {
            eprintln!("list failed: {e}");
            return;
        }
    };
    let mut s = st.lock().unwrap();
    let prev_idx = s.items.iter().position(|it| it.id == s.selected_id);
    let had_selection = s.selected_id > 0;
    s.items = res.items;
    s.total = res.total;
    s.list_page = 1;
    s.multi.clear();
    if !s.items.iter().any(|it| it.id == s.selected_id) {
        // 旧版 refresh：已选中的索引仍有效时保留索引（换到新列表同一位置），越界则 -1。
        s.selected_id = if had_selection {
            prev_idx
                .and_then(|i| s.items.get(i))
                .map(|it| it.id)
                .unwrap_or(-1)
        } else {
            s.items.first().map(|it| it.id).unwrap_or(-1)
        };
    }
    drop(s);
    render_items(ui, st);
}

/// 追加下一页（滚动到距底部 1/4 时由 Slint 的 list-near-end 回调触发）。
struct LoadMoreGuard;
impl Drop for LoadMoreGuard {
    fn drop(&mut self) {
        LIST_LOADING_MORE.store(false, Ordering::SeqCst);
    }
}

fn load_more(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    // 滚动到底的一次回调里可能因为 content-height 改变再次回调；禁止重入与级联加载。
    if LIST_LOADING_MORE.swap(true, Ordering::SeqCst) {
        return;
    }
    let _load_more_guard = LoadMoreGuard;
    let (filter, keyword, offset, total) = {
        let s = st.lock().unwrap();
        (s.filter, s.keyword.clone(), s.items.len(), s.total)
    };
    if offset as i64 >= total {
        return;
    }
    let (kind, favorite) = filter_kind(filter);
    let result = {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        repo.list(&ListQuery {
            keyword,
            kind,
            favorite,
            limit: 20,
            offset: offset as i64,
        })
    };
    let res = match result {
        Ok(r) => r,
        Err(e) => {
            eprintln!("load_more failed: {e}");
            return;
        }
    };
    if res.items.is_empty() {
        return;
    }
    let mut s = st.lock().unwrap();
    s.list_page += 1;
    s.total = res.total;
    s.items.extend(res.items);
    drop(s);
    render_items(ui, st);
}

fn toast(ui: &AppWindow, st: &Arc<Mutex<State>>, zh: &str) {
    let lang = { st.lock().unwrap().settings.language.clone() };
    show_toast(ui, &crate::i18n::tr(&lang, zh));
}

fn show_toast(ui: &AppWindow, text: &str) {
    ui.set_toast(SharedString::from(text.to_string()));
    let w = ui.as_weak();
    // 简单自动消失：不阻塞 UI 线程。
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1800));
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = w.upgrade() {
                if !ui.get_toast().is_empty() {
                    ui.set_toast(SharedString::default());
                }
            }
        });
    });
}

fn apply_theme(ui: &AppWindow, dark: bool) {
    ui.set_dark(dark);
    ui.global::<Palette>().set_dark(dark);
}

fn apply_mica_visual(ui: &AppWindow, enabled: bool) -> bool {
    let ok = platform::apply_mica(platform::our_window(), enabled, ui.get_dark());
    let active = enabled && ok;
    ui.set_mica_active(active);
    ui.global::<Palette>().set_mica(active);
    if enabled && !ok {
        crate::logging::info("mica unsupported: DwmSetWindowAttribute failed, fallback to opaque");
    }
    ok || !enabled
}

fn fill_settings_ui(ui: &AppWindow, s: &Settings, paths: &Paths) {
    apply_theme(ui, s.is_dark());
    ui.set_setting_dark(s.is_dark());
    ui.set_setting_max_items(s.max_items as i32);
    ui.set_setting_max_days(s.max_days as i32);
    ui.set_setting_max_items_text(s.max_items.to_string().into());
    ui.set_setting_max_days_text(s.max_days.to_string().into());
    ui.set_setting_emoji_enabled(s.emoji_enabled);
    ui.set_setting_extended_emoji(s.extended_emoji);
    ui.set_setting_tab_hotkeys(s.tab_hotkeys_enabled);
    ui.set_setting_auto_start(s.auto_start);
    ui.set_setting_hotkey(display_hotkey(&s.hotkey_modifiers, &s.hotkey_key).into());
    ui.set_setting_data_dir(paths.root.to_string_lossy().to_string().into());
    ui.set_emoji_enabled(s.emoji_enabled);
    ui.set_f_auto_start(s.auto_start);
    ui.set_f_silent_start(s.silent_start);
    ui.set_f_show_tray(s.show_tray_icon);
    ui.set_f_show_taskbar(s.show_taskbar_icon);
    ui.set_f_language(match s.language.as_str() {
        "zh-TW" => 1,
        "en" => 2,
        _ => 0,
    });
    ui.set_f_tray_style(if s.tray_icon_style == "gray" { 1 } else { 0 });
    ui.set_f_mica(s.mica_enabled);
    ui.set_f_mica_strength(s.mica_strength as f32);
    ui.global::<Palette>()
        .set_mica_strength(s.mica_strength as f32);
    if let Some((r, g, b)) = platform::system_accent_rgb() {
        let accent = slint::Color::from_rgb_u8(r, g, b);
        ui.set_accent_color(accent);
        ui.global::<Palette>().set_accent(accent);
    }
    ui.set_f_paste_trigger(if s.paste_trigger == "single" { 0 } else { 1 });
    ui.set_f_window_pos(match s.window_position.as_str() {
        "follow" => 0,
        "remember" => 1,
        _ => 2,
    });
    ui.set_f_scroll_top(s.scroll_top_on_show);
    ui.set_f_reset_filter(s.reset_filter_on_show);
    ui.set_f_clear_search(s.clear_search_on_show);
}

fn hide_panel(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    if dev_mode() {
        return; // 开发模式：窗口始终保持可见
    }
    {
        let mut s = st.lock().unwrap();
        if s.settings.window_position == "remember" {
            s.last_window_pos = platform::window_origin(platform::our_window());
        }
    }
    WINDOW_VISIBLE.store(false, Ordering::SeqCst);
    let _ = ui.hide();
    let mut s = st.lock().unwrap();
    if s.page == PAGE_SETTINGS {
        s.page = PAGE_MAIN;
    }
    drop(s);
    ui.set_page(PAGE_MAIN);
}

fn show_panel(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let prev = platform::foreground_hwnd();
    let (reset_filter, clear_search, scroll_top, topmost, window_pos, last_pos) = {
        let mut s = st.lock().unwrap();
        let suppress = std::mem::take(&mut s.skip_next_show_reset);
        if !s.enter_done {
            s.enter_done = true;
            s.enter_anim = true;
        }
        s.prev_hwnd = prev;
        if s.settings.reset_filter_on_show && !suppress {
            s.filter = 0;
        }
        if s.settings.clear_search_on_show {
            s.keyword.clear();
            s.emoji_keyword.clear();
        }
        if s.settings.scroll_top_on_show && !suppress {
            s.selected_id = -1;
        }
        s.page = PAGE_MAIN;
        (
            s.settings.reset_filter_on_show && !suppress,
            s.settings.clear_search_on_show,
            s.settings.scroll_top_on_show && !suppress,
            s.topmost,
            s.settings.window_position.clone(),
            s.last_window_pos,
        )
    };
    ui.set_page(PAGE_MAIN);
    if reset_filter {
        ui.set_filter(0);
    }
    if clear_search {
        ui.set_search_text(SharedString::default());
    }
    let main_kw = { st.lock().unwrap().keyword.clone() };
    ui.set_search_text(SharedString::from(main_kw));
    // 先显示再定位 / 激活（与旧版一致：失焦隐藏由 focus watch 处理）。
    let _ = ui.window().show();
    let hwnd = platform::our_window();
    WINDOW_VISIBLE.store(true, Ordering::SeqCst);
    let show_taskbar = { st.lock().unwrap().settings.show_taskbar_icon };
    platform::set_taskbar_visible(hwnd, show_taskbar);
    match window_pos.as_str() {
        "follow" => platform::position_at_cursor(hwnd),
        "remember" => {
            if let Some((x, y)) = last_pos {
                platform::move_window(hwnd, x, y)
            } else {
                platform::center_window(hwnd)
            }
        }
        _ => platform::center_window(hwnd),
    }
    if scroll_top {
        ui.set_main_scroll_y(0.0);
    }
    let mica = st.lock().unwrap().settings.mica_enabled;
    if mica && !ui.get_mica_active() {
        // 首次启用 Mica 时窗口刚刚已经 show 过一次。先隐藏，在不可见状态完成
        // captionless 样式切换和 DWM 属性设置，再重新显示，让首次激活的
        // WM_NCACTIVATE 进来时已有的 lParam=-1 子类处理能正常生效。
        let _ = ui.window().hide();
        platform::apply_window_chrome(hwnd);
        let _ = apply_mica_visual(ui, true);
        let _ = ui.window().show();
        ui.window().request_redraw();
    }
    platform::activate_window(hwnd);
    platform::apply_window_chrome(hwnd);
    let _ = apply_mica_visual(ui, mica);
    if topmost {
        platform::set_topmost(hwnd, true);
    }
    ui.invoke_focus_search();
    reload(ui, st);
    // 仅开发/截图用：ARPEGGIO_START_PAGE=emoji|settings 可直接打开对应页面
    match std::env::var("ARPEGGIO_START_PAGE").as_deref() {
        Ok("export-diagnostics") => {
            export_diagnostics(ui, st);
        }
        Ok("emoji") => {
            {
                st.lock().unwrap().page = PAGE_EMOJI;
            }
            ui.set_page(PAGE_EMOJI);
            fill_emoji(ui, st);
        }
        Ok("settings") => {
            let s = st.lock().unwrap();
            fill_settings_ui(ui, &s.settings, &s.paths);
            drop(s);
            st.lock().unwrap().page = PAGE_SETTINGS;
            let tab = std::env::var("ARPEGGIO_SETTINGS_TAB")
                .ok()
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            ui.set_settings_tab(tab);
            ui.set_page(PAGE_SETTINGS);
            if std::env::var("ARPEGGIO_CHECK_UPDATE").is_ok() {
                ui.invoke_check_update();
            }
        }
        Ok("detail-code") => {
            let list = {
                let s = st.lock().unwrap();
                let repo = s.repo.lock().unwrap();
                repo.list(&ListQuery {
                    kind: "code".into(),
                    limit: 1,
                    ..Default::default()
                })
                .ok()
            };
            if let Some(res) = list {
                if let Some(first) = res.items.first() {
                    let id = first.id;
                    st.lock().unwrap().items = res.items;
                    details_for(ui, st, id);
                }
            }
        }
        Ok("detail-image") => {
            let id = {
                st.lock()
                    .unwrap()
                    .items
                    .iter()
                    .find(|i| i.kind == "image")
                    .map(|i| i.id)
                    .unwrap_or(-1)
            };
            if id > 0 {
                details_for(ui, st, id);
            }
        }
        Ok("menu") => {
            let id = { st.lock().unwrap().items.first().map(|i| i.id).unwrap_or(-1) };
            if id > 0 {
                open_context_menu(ui, st, id, 330.0, 230.0, false);
            }
        }
        _ => {}
    }
    // 仅供开发/截图验证：ARPEGGIO_START_FILTER=0..6 可直接打开对应筛选页。
    if let Ok(v) = std::env::var("ARPEGGIO_START_FILTER") {
        if let Ok(f) = v.parse::<usize>() {
            let f = f.min(6);
            {
                let mut s = st.lock().unwrap();
                s.filter = f;
                s.page = PAGE_MAIN;
            }
            ui.set_filter(f as i32);
            ui.set_page(PAGE_MAIN);
            reload(ui, st);
        }
    }
    let _ = scroll_top;
}

fn toggle_panel(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    if ui.window().is_visible() {
        hide_panel(ui, st);
    } else {
        show_panel(ui, st);
    }
}

fn toggle_favorite(ui: &AppWindow, st: &Arc<Mutex<State>>, id: i64) {
    let cur = current_item(st, id).map(|i| i.favorite).unwrap_or(false);
    {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        let _ = repo.set_favorite(id, !cur);
    }
    reload(ui, st);
}

fn toggle_pin(ui: &AppWindow, st: &Arc<Mutex<State>>, id: i64) {
    let cur = current_item(st, id).map(|i| i.pinned).unwrap_or(false);
    {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        let _ = repo.set_pinned(id, !cur);
    }
    reload(ui, st);
}

fn ask_delete(ui: &AppWindow, st: &Arc<Mutex<State>>, ids: Vec<i64>) {
    let ids: Vec<i64> = ids
        .into_iter()
        .filter(|id| current_item(st, *id).map(|i| !i.favorite).unwrap_or(false))
        .collect();
    let lang = { st.lock().unwrap().settings.language.clone() };
    if ids.is_empty() {
        show_toast(ui, &crate::i18n::tr(&lang, "已收藏，不能删除。"));
        return;
    }
    let msg = crate::i18n::delete_confirm(&lang, ids.len());
    {
        let mut s = st.lock().unwrap();
        s.pending_action = "delete".into();
        s.pending_delete = ids;
    }
    ui.set_confirm_message(msg.into());
    ui.set_ctx_visible(false);
    ui.set_confirm_visible(true);
}

fn do_delete_ids(ui: &AppWindow, st: &Arc<Mutex<State>>, ids: &[i64]) {
    {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        for id in ids {
            if let Err(e) = repo.delete(*id) {
                eprintln!("delete {id}: {e}");
            }
        }
    }
    {
        let mut s = st.lock().unwrap();
        for id in ids {
            s.thumb_cache.remove(id);
            clear_thumb_view_cache();
            s.items.retain(|i| i.id != *id);
        }
        s.multi.retain(|x| !ids.contains(x));
        if ids.contains(&s.selected_id) {
            s.selected_id = -1;
        }
    }
    reload(ui, st);
}

fn open_context_menu(ui: &AppWindow, st: &Arc<Mutex<State>>, id: i64, x: f32, y: f32, ctrl: bool) {
    let Some(it) = current_item(st, id) else {
        return;
    };
    // 旧版右键选择语义：普通右键只选当前项（除非它已在多选中）；
    // Ctrl+右键切换该项是否属于多选集合、不清空其它选中项。
    {
        let mut s = st.lock().unwrap();
        if ctrl {
            if s.multi.is_empty() && s.selected_id > 0 && s.selected_id != id {
                let sid = s.selected_id;
                s.multi.push(sid);
            }
            if let Some(pos) = s.multi.iter().position(|x| *x == id) {
                s.multi.remove(pos);
                if s.multi.is_empty() {
                    s.selected_id = -1;
                } else {
                    s.selected_id = *s.multi.last().unwrap();
                }
            } else {
                s.multi.push(id);
                s.selected_id = id;
            }
        } else if s.multi.contains(&id) {
            s.selected_id = id;
        } else {
            s.multi.clear();
            s.selected_id = id;
        }
    }
    render_items(ui, st);
    let multi_on = { st.lock().unwrap().multi.len() > 1 };
    st.lock().unwrap().context_id = id;
    ui.set_ctx_id(id as i32);
    ui.set_ctx_favorite(it.favorite);
    ui.set_ctx_pinned(it.pinned);
    ui.set_ctx_is_image(it.kind == "image");
    ui.set_ctx_is_file(it.kind == "file");
    ui.set_ctx_is_link(it.kind == "link");
    ui.set_ctx_multi(multi_on);
    ui.set_ctx_x(x);
    ui.set_ctx_y(y);
    ui.set_ctx_visible(true);
}

fn current_item(st: &Arc<Mutex<State>>, id: i64) -> Option<ClipItem> {
    let s = st.lock().unwrap();
    s.items.iter().find(|it| it.id == id).cloned()
}

fn paste_item(ui: &AppWindow, st: &Arc<Mutex<State>>, id: i64) {
    let (kind, content, prev, hide) = {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        let got = repo.get_content(id);
        match got {
            Ok((kind, content)) => (kind, content, s.prev_hwnd, s.settings.hide_on_paste),
            Err(e) => {
                eprintln!("paste get_content: {e}");
                return;
            }
        }
    };
    // 写剪贴板并抑制自捕获
    let ok = clipboard::write_item(&kind, &content);
    if !ok {
        toast(ui, st, "写入剪贴板失败");
        return;
    }
    let _ = hide;
    // 旧版语义：粘贴后隐藏面板、把焦点还给原窗口、再发 Ctrl+V。
    hide_panel(ui, st);
    if prev != 0 {
        platform::activate_window(prev);
    }
    std::thread::sleep(Duration::from_millis(120));
    platform::simulate_ctrl_v();
    // 隐藏后把页面回到主视图
    let mut s = st.lock().unwrap();
    s.page = PAGE_MAIN;
}

fn copy_item(ui: &AppWindow, st: &Arc<Mutex<State>>, id: i64) {
    let result = {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        repo.get_content(id)
    };
    match result {
        Ok((kind, content)) => {
            if clipboard::write_item(&kind, &content) {
                toast(ui, st, "已复制");
            } else {
                toast(ui, st, "复制失败");
            }
        }
        Err(e) => eprintln!("copy: {e}"),
    }
}

fn details_for(ui: &AppWindow, st: &Arc<Mutex<State>>, id: i64) {
    let (kind, content, meta, lang, item_lang, dark) = {
        let s = st.lock().unwrap();
        let it = s.items.iter().find(|i| i.id == id).cloned();
        let Some(it) = it else {
            return;
        };
        let repo = s.repo.lock().unwrap();
        let c = repo.get_content(id).map(|x| x.1).unwrap_or_default();
        (
            it.kind.clone(),
            c,
            meta_parts_lang(&it, &s.settings.language).join(" · "),
            s.settings.language.clone(),
            it.language.clone(),
            s.settings.is_dark(),
        )
    };
    ui.set_detail_id(id as i32);
    ui.set_detail_is_link(kind == "link");
    if kind == "image" {
        ui.set_detail_is_code(false);
        ui.set_detail_content(SharedString::from(crate::i18n::image_detail(
            &lang,
            content.len(),
        )));
        // 先用已有的列表缩略图立刻顶上，再在后台解码 900px 详情预览；小图不放大。
        let initial = THUMB_VIEW_CACHE.with(|cache| cache.borrow().get(&id).cloned());
        if let Some(img) = initial {
            ui.set_detail_image(img);
            ui.set_detail_is_image(true);
        } else {
            ui.set_detail_is_image(false);
        }
        let weak = ui.as_weak();
        let expected = id as i32;
        std::thread::spawn(move || {
            platform::lower_current_thread_priority();
            if let Some((w, h, raw)) = decode_image_rgba(&content, 900) {
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = weak.upgrade() {
                        if ui.get_detail_visible() && ui.get_detail_id() == expected {
                            ui.set_detail_image(image_from_rgba(w, h, &raw));
                            ui.set_detail_is_image(true);
                        }
                    }
                });
            }
        });
    } else {
        let text = String::from_utf8_lossy(&content).to_string();
        // 旧版：单图片文件在详情里也显示图片预览。
        let file_image = if kind == "file" {
            let names: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
            if names.len() == 1 && is_image_file_name(names[0].trim()) {
                std::fs::read(names[0].trim())
                    .ok()
                    .and_then(|b| image_from_png(&b, 900))
            } else {
                None
            }
        } else {
            None
        };
        if let Some(img) = file_image {
            let bytes = text
                .lines()
                .next()
                .and_then(|p| std::fs::metadata(p.trim()).ok())
                .map(|m| m.len() as usize)
                .unwrap_or(0);
            ui.set_detail_is_code(false);
            ui.set_detail_content(SharedString::from(crate::i18n::image_detail(&lang, bytes)));
            ui.set_detail_image(img);
            ui.set_detail_is_image(true);
        } else {
            ui.set_detail_is_image(false);
            ui.set_detail_content(SharedString::from(text.clone()));
            if kind == "code" {
                let markup = highlight::to_markup(&text, &item_lang, dark);
                if let Ok(styled) = slint::StyledText::from_markdown(&markup) {
                    ui.set_detail_styled(styled);
                    ui.set_detail_is_code(true);
                } else {
                    ui.set_detail_is_code(false);
                }
            } else {
                ui.set_detail_is_code(false);
            }
        }
    }
    ui.set_detail_meta(meta.into());
    ui.set_detail_visible(true);
}
fn register_hotkeys(ui_weak: Weak<AppWindow>, st: &Arc<Mutex<State>>) -> Option<HotkeyService> {
    if dev_mode() {
        return None; // 开发模式：不 hook 全局热键
    }
    let (mut specs, enabled_tabs, hotkey) = {
        let s = st.lock().unwrap();
        (
            Vec::<HotkeySpec>::new(),
            s.settings.tab_hotkeys_enabled,
            (
                s.settings.hotkey_modifiers.clone(),
                s.settings.hotkey_key.clone(),
            ),
        )
    };
    if let Some((mods, vk)) = parse_hotkey(&hotkey.0, &hotkey.1) {
        specs.push(HotkeySpec { id: 1, mods, vk });
    } else {
        eprintln!("cannot parse main hotkey {:?}", hotkey);
    }
    if enabled_tabs {
        let tab_mods = crate::hotkey::parse_mods(&["alt".to_string()]);
        for i in 1..=6u32 {
            let key = i.to_string();
            if let Some(vk) = crate::hotkey::vk_from_name(&key) {
                specs.push(HotkeySpec {
                    id: 10 + i,
                    mods: tab_mods,
                    vk,
                });
            }
        }
    }
    if specs.is_empty() {
        return None;
    }
    let weak = ui_weak.clone();
    let st_cb = st.clone();
    let service = spawn_hotkeys(specs, move |id| {
        let weak = weak.clone();
        let st_cb = st_cb.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            match id {
                1 => toggle_panel(&ui, &st_cb),
                11..=16 => {
                    let filter = (id - 10) as usize;
                    let kw = {
                        let mut s = st_cb.lock().unwrap();
                        s.filter = filter;
                        s.page = PAGE_MAIN;
                        s.keyword.clone()
                    };
                    ui.set_search_text(SharedString::from(kw));
                    ui.set_page(PAGE_MAIN);
                    ui.set_filter(filter as i32);
                    reload(&ui, &st_cb);
                    if !ui.window().is_visible() {
                        st_cb.lock().unwrap().skip_next_show_reset = true;
                        show_panel(&ui, &st_cb);
                    }
                }
                _ => {}
            }
        });
    });
    Some(service)
}

fn fill_emoji(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (entries, cats, cat, keyword, lang, extended, skin) = {
        let s = st.lock().unwrap();
        (
            s.emoji.clone(),
            s.emoji_cats.clone(),
            s.emoji_cat,
            s.emoji_keyword.to_lowercase(),
            s.settings.language.clone(),
            s.settings.extended_emoji,
            s.emoji_skin,
        )
    };
    let cats: Vec<String> = cats
        .iter()
        .enumerate()
        .map(|(i, c)| crate::i18n::emoji_cat(&lang, i, c))
        .collect();
    let skin = if extended { skin.min(5) } else { 0 };
    let kw = keyword.trim().to_string();
    let mut chars: Vec<String> = entries
        .iter()
        .filter(|e| cat == 0 || e.c == cat)
        .filter(|e| extended || (e.c != 6 && e.c != 8))
        .filter(|e| {
            kw.is_empty()
                || e.name.to_lowercase().contains(&kw)
                || e.k.contains(&kw)
                || e.ch.contains(&kw)
        })
        .map(|e| e.skins.get(skin).cloned().unwrap_or_else(|| e.ch.clone()))
        .collect();
    let total_emoji = chars.len() as i32;
    let mut rows: Vec<EmojiRow> = Vec::new();
    for chunk in chars.chunks(12) {
        let mut cells: [String; 12] = Default::default();
        for (i, ch) in chunk.iter().enumerate() {
            cells[i] = ch.clone();
        }
        rows.push(EmojiRow {
            c0: cells[0].clone().into(),
            c1: cells[1].clone().into(),
            c2: cells[2].clone().into(),
            c3: cells[3].clone().into(),
            c4: cells[4].clone().into(),
            c5: cells[5].clone().into(),
            c6: cells[6].clone().into(),
            c7: cells[7].clone().into(),
            c8: cells[8].clone().into(),
            c9: cells[9].clone().into(),
            c10: cells[10].clone().into(),
            c11: cells[11].clone().into(),
        });
    }
    chars.clear();
    ui.set_total(total_emoji);
    ui.set_emoji_rows(ModelRc::new(VecModel::from(rows)));
    let cat_model: Vec<SharedString> = cats.iter().map(|s| s.as_str().into()).collect();
    ui.set_emoji_cats(ModelRc::new(VecModel::from(cat_model)));
    ui.set_emoji_cat(cat as i32);
    ui.set_emoji_skin(skin as i32);
}

fn choose_save_path(
    ui: &AppWindow,
    default_name: &str,
    filters: &[(&str, &str)],
    ext: &str,
    title: &str,
) -> Option<std::path::PathBuf> {
    DIALOG_OPEN.store(true, Ordering::SeqCst);
    let path = platform::save_file_dialog(default_name, filters, ext, title);
    DIALOG_OPEN.store(false, Ordering::SeqCst);
    platform::activate_window(platform::our_window());
    ui.invoke_focus_search();
    path
}

fn export_json(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (items, root) = {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        let list = repo
            .list(&ListQuery {
                limit: 100000,
                ..Default::default()
            })
            .map(|r| r.items)
            .unwrap_or_default();
        (list, s.paths.root.clone())
    };
    let arr: Vec<serde_json::Value> = items
        .iter()
        .map(|it| {
            serde_json::json!({
                "id": it.id, "type": it.kind, "preview": it.preview, "note": it.note,
                "size": it.size, "charCount": it.char_count, "favorite": it.favorite,
                "pinned": it.pinned, "createdAt": it.created_at, "updatedAt": it.updated_at
            })
        })
        .collect();
    let default_file = root.join(format!(
        "arpeggio-export-{}.json",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    let Some(file) = choose_save_path(
        ui,
        &default_file.to_string_lossy(),
        &[("JSON", "*.json"), ("All files", "*.*")],
        "json",
        "导出 JSON",
    ) else {
        return;
    };
    match std::fs::write(
        &file,
        serde_json::to_string_pretty(&arr).unwrap_or_default(),
    ) {
        Ok(_) => {
            let lang = { st.lock().unwrap().settings.language.clone() };
            show_toast(
                ui,
                &crate::i18n::export_ok(&lang, &file.display().to_string()),
            );
        }
        Err(e) => {
            let lang = { st.lock().unwrap().settings.language.clone() };
            show_toast(ui, &crate::i18n::export_err(&lang, &e.to_string()));
        }
    }
}

fn lang_code(lang: &str) -> &'static str {
    match lang {
        "en" => "en",
        "zh-TW" => "zh-TW",
        _ => "zh",
    }
}

fn display_hotkey(mods: &[String], key: &str) -> String {
    let parts: Vec<String> = mods
        .iter()
        .map(|m| match m.to_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_string(),
            "shift" => "Shift".to_string(),
            "alt" => "Alt".to_string(),
            "cmd" | "super" | "win" => "Cmd".to_string(),
            other => other.to_string(),
        })
        .collect();
    if parts.is_empty() {
        key.to_string()
    } else {
        format!("{}+{}", parts.join("+"), key)
    }
}

fn normalize_hotkey_text(text: &str) -> Option<String> {
    match text {
        " " => return Some("Space".into()),
        "\t" => return Some("Tab".into()),
        "\n" | "\r" => return Some("Enter".into()),
        "\u{1b}" => return Some("Escape".into()),
        "\u{7f}" => return Some("Delete".into()),
        "\u{8}" => return Some("Backspace".into()),
        "\u{F700}" => return Some("Up".into()),
        "\u{F701}" => return Some("Down".into()),
        "\u{F702}" => return Some("Left".into()),
        "\u{F703}" => return Some("Right".into()),
        _ => {}
    }
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let code = c as u32;
    if (0xF704..=0xF71B).contains(&code) {
        return Some(format!("F{}", code - 0xF704 + 1));
    }
    if c.is_ascii_alphanumeric() || "\x60,-./;'[]\\=".contains(c) {
        return Some(if c.is_ascii_alphabetic() {
            c.to_ascii_uppercase().to_string()
        } else {
            c.to_string()
        });
    }
    None
}

fn export_diagnostics(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (root, lang) = {
        let s = st.lock().unwrap();
        (s.paths.root.clone(), s.settings.language.clone())
    };
    let default_file = root.join(format!(
        "Arpeggio-diag-{}.zip",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    let Some(path) = choose_save_path(
        ui,
        &default_file.to_string_lossy(),
        &[("ZIP", "*.zip"), ("All files", "*.*")],
        "zip",
        "导出诊断包",
    ) else {
        return;
    };
    match crate::diagnostics::export_to(&root, &path) {
        Ok(()) => show_toast(
            ui,
            &crate::i18n::diag_ok(&lang, &path.display().to_string()),
        ),
        Err(e) => show_toast(ui, &crate::i18n::diag_err(&lang, &e.to_string())),
    }
}

fn version_gt(latest: &str, current: &str) -> bool {
    fn nums(s: &str) -> Vec<u64> {
        s.trim_start_matches('v')
            .split('.')
            .map(|p| {
                p.split(|c: char| !c.is_ascii_digit())
                    .next()
                    .unwrap_or("")
                    .parse()
                    .unwrap_or(0)
            })
            .collect()
    }
    let a = nums(latest);
    let b = nums(current);
    let n = a.len().max(b.len());
    (0..n)
        .find_map(|i| {
            let x = a.get(i).copied().unwrap_or(0);
            let y = b.get(i).copied().unwrap_or(0);
            if x != y {
                Some(x > y)
            } else {
                None
            }
        })
        .unwrap_or(false)
}

fn check_latest_release() -> Result<Option<(String, String)>, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let out = std::process::Command::new("curl.exe")
        .args([
            "-sS",
            "-L",
            "--max-time",
            "10",
            "-w",
            "\n%{http_code}",
            "-H",
            "User-Agent: Arpeggio",
            "-H",
            "Accept: application/vnd.github+json",
            "https://api.github.com/repos/Crequency/Arpeggio/releases/latest",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("curl: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut it = text.trim_end().rsplitn(2, '\n');
    let code = it.next().unwrap_or("").trim();
    let body = it.next().unwrap_or("");
    if code == "404" {
        return Ok(None);
    }
    if code != "200" {
        return Err(format!("HTTP {code}"));
    }
    let v: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let tag = v.get("tag_name").and_then(|x| x.as_str()).unwrap_or("");
    let url = v.get("html_url").and_then(|x| x.as_str()).unwrap_or("");
    if tag.is_empty() {
        return Ok(None);
    }
    if version_gt(tag.trim_start_matches('v'), env!("CARGO_PKG_VERSION")) {
        Ok(Some((tag.to_string(), url.to_string())))
    } else {
        Ok(None)
    }
}

fn ensure_selected_visible(ui: &AppWindow, st: &Arc<Mutex<State>>, id: i64) {
    let geom = { st.lock().unwrap().item_geom.get(&id).copied() };
    let (Some((y, h)), vh) = (geom, ui.get_main_viewport_height()) else {
        return;
    };
    if vh <= 0.0 {
        return;
    }
    let top = -ui.get_main_scroll_y();
    let bottom = top + vh;
    let new_top = if y < top {
        y
    } else if y + h > bottom {
        y + h - vh
    } else {
        return;
    };
    ui.set_main_scroll_y(-new_top.max(0.0));
}

fn handle_key(ui: &AppWindow, st: &Arc<Mutex<State>>, key: &str) {
    // 弹窗打开时旧版会吞掉所有按键：确认框 Enter/Escape，备注框交由其自己的输入框。
    if ui.get_confirm_visible() {
        if key == "enter" {
            ui.invoke_confirm_ok();
        } else if key == "escape" {
            ui.invoke_confirm_cancel();
        }
        return;
    }
    if ui.get_note_visible() {
        return;
    }
    if key == "export-json" {
        export_json(ui, st);
        return;
    }
    if key == "export-diagnostics" {
        export_diagnostics(ui, st);
        return;
    }
    match key {
        "escape" => {
            if ui.get_ctx_visible() {
                ui.set_ctx_visible(false);
                return;
            }
            if ui.get_detail_visible() {
                ui.set_detail_visible(false);
                return;
            }
            let page = { st.lock().unwrap().page };
            if page != PAGE_MAIN {
                close_settings_or_page(ui, st);
                return;
            }
            let has_selection = {
                let s = st.lock().unwrap();
                s.selected_id > 0 || !s.multi.is_empty()
            };
            if has_selection {
                {
                    let mut s = st.lock().unwrap();
                    s.selected_id = -1;
                    s.multi.clear();
                }
                ui.set_selected_id(-1);
                render_items(ui, st);
                return;
            }
            hide_panel(ui, st);
        }
        "tab" | "right" | "left" | "shift-tab" => {
            let page = { st.lock().unwrap().page };
            if page == PAGE_EMOJI && (key == "tab" || key == "shift-tab") {
                let len = { st.lock().unwrap().emoji_cats.len() };
                if len > 0 {
                    let next = {
                        let mut s = st.lock().unwrap();
                        let delta: isize = if key == "shift-tab" { -1 } else { 1 };
                        let n = ((s.emoji_cat as isize + delta).rem_euclid(len as isize)) as usize;
                        s.emoji_cat = n;
                        n
                    };
                    let _ = next;
                    fill_emoji(ui, st);
                }
                return;
            }
            if page != PAGE_MAIN {
                return;
            }
            let delta: i32 = if key == "left" || key == "shift-tab" {
                -1
            } else {
                1
            };
            let mut s = st.lock().unwrap();
            let next = ((s.filter as i32 + delta).rem_euclid(7)) as usize;
            s.filter = next;
            drop(s);
            ui.set_filter(next as i32);
            reload(ui, st);
        }
        "up" | "down" => {
            let page = { st.lock().unwrap().page };
            if page != PAGE_MAIN {
                return;
            }
            let mut s = st.lock().unwrap();
            if s.items.is_empty() {
                return;
            }
            let cur = s.items.iter().position(|i| i.id == s.selected_id);
            let next = if let Some(cur) = cur {
                if key == "down" {
                    (cur + 1).min(s.items.len() - 1)
                } else {
                    cur.saturating_sub(1)
                }
            } else {
                0
            };
            s.selected_id = s.items[next].id;
            let id = s.selected_id;
            drop(s);
            ui.set_selected_id(id as i32);
            ensure_selected_visible(ui, st, id);
        }
        "enter" => {
            let page = { st.lock().unwrap().page };
            if page != PAGE_MAIN {
                return;
            }
            let id = { st.lock().unwrap().selected_id };
            if id > 0 {
                paste_item(ui, st, id);
            }
        }
        "space" => {
            let page = { st.lock().unwrap().page };
            if page != PAGE_MAIN || !ui.get_search_text().is_empty() {
                return;
            }
            let (id, kind) = {
                let s = st.lock().unwrap();
                let it = s.items.iter().find(|i| i.id == s.selected_id);
                (
                    s.selected_id,
                    it.map(|i| i.kind.clone()).unwrap_or_default(),
                )
            };
            if id <= 0 {
                return;
            }
            if ui.get_detail_visible() {
                ui.set_detail_visible(false);
                st.lock().unwrap().last_space_at = None;
                return;
            }
            let has_primary = matches!(kind.as_str(), "image" | "file" | "link");
            if !has_primary {
                st.lock().unwrap().last_space_at = None;
                details_for(ui, st, id);
                return;
            }
            let now = Instant::now();
            let is_double = {
                let mut s = st.lock().unwrap();
                let d = s
                    .last_space_at
                    .map(|t| now.duration_since(t) < Duration::from_millis(200))
                    .unwrap_or(false);
                s.last_space_at = if d { None } else { Some(now) };
                d
            };
            if is_double {
                {
                    let mut s = st.lock().unwrap();
                    s.space_token = s.space_token.wrapping_add(1);
                }
                match kind.as_str() {
                    "image" => ui.invoke_save_image(id as i32),
                    "file" => ui.invoke_reveal_file(id as i32),
                    "link" => ui.invoke_open_link(id as i32),
                    _ => {}
                }
            } else {
                let token = {
                    let mut s = st.lock().unwrap();
                    s.space_token = s.space_token.wrapping_add(1);
                    s.space_token
                };
                let weak = ui.as_weak();
                let stc = st.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(200));
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak.upgrade() {
                            let ok = {
                                let mut s = stc.lock().unwrap();
                                if s.space_token == token
                                    && s.selected_id == id
                                    && s.page == PAGE_MAIN
                                    && !ui.get_detail_visible()
                                {
                                    s.space_token = s.space_token.wrapping_add(1);
                                    true
                                } else {
                                    false
                                }
                            };
                            if ok {
                                details_for(&ui, &stc, id);
                            }
                        }
                    });
                });
            }
        }
        "delete" => {
            let page = { st.lock().unwrap().page };
            if page != PAGE_MAIN {
                return;
            }
            let ids: Vec<i64> = {
                let s = st.lock().unwrap();
                if s.multi.len() > 1 {
                    s.multi.clone()
                } else if s.selected_id > 0 {
                    vec![s.selected_id]
                } else {
                    Vec::new()
                }
            };
            if !ids.is_empty() {
                ask_delete(ui, st, ids);
            }
        }
        _ => {}
    }
}
fn close_settings_or_page(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let kw = {
        let mut s = st.lock().unwrap();
        s.page = PAGE_MAIN;
        s.keyword.clone()
    };
    ui.set_search_text(SharedString::from(kw));
    ui.set_page(PAGE_MAIN);
    reload(ui, st);
    ui.invoke_focus_search();
}

fn commit_setting_number(ui: &AppWindow, st: &Arc<Mutex<State>>, which: i32, text: SharedString) {
    let parsed = text.trim().parse::<i64>().ok().map(|v| v.clamp(0, 100000));
    let cur = {
        let s = st.lock().unwrap();
        if which == 0 {
            s.settings.max_items
        } else {
            s.settings.max_days
        }
    };
    let Some(n) = parsed else {
        if which == 0 {
            ui.set_setting_max_items_text(cur.to_string().into());
        } else {
            ui.set_setting_max_days_text(cur.to_string().into());
        }
        toast(ui, st, "请输入有效的数字（0–100000）");
        return;
    };
    if n == cur {
        if which == 0 {
            ui.set_setting_max_items_text(cur.to_string().into());
        } else {
            ui.set_setting_max_days_text(cur.to_string().into());
        }
        return;
    }
    if which == 0 {
        ui.set_setting_max_items(n as i32);
    } else {
        ui.set_setting_max_days(n as i32);
    }
    save_settings_from_ui(ui, st);
    let s = st.lock().unwrap();
    fill_settings_ui(ui, &s.settings, &s.paths);
}

fn save_settings_from_ui(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let old = {
        let s = st.lock().unwrap();
        (
            s.settings.max_items,
            s.settings.max_days,
            s.settings.auto_start,
            s.settings.language.clone(),
        )
    };
    let dark = ui.get_setting_dark();
    let max_items = ui.get_setting_max_items() as i64;
    let max_days = ui.get_setting_max_days() as i64;
    let emoji_enabled = ui.get_setting_emoji_enabled();
    let emoji_full = ui.get_setting_extended_emoji();
    let tab_hotkeys = ui.get_setting_tab_hotkeys();
    let f_auto = ui.get_f_auto_start();
    let f_silent = ui.get_f_silent_start();
    let f_tray = ui.get_f_show_tray();
    let f_taskbar = ui.get_f_show_taskbar();
    let f_lang = ui.get_f_language();
    let f_tray_style = ui.get_f_tray_style();
    let f_mica = ui.get_f_mica();
    let f_mica_strength = ui.get_f_mica_strength();
    let f_paste = ui.get_f_paste_trigger();
    let f_wpos = ui.get_f_window_pos();
    let f_scroll = ui.get_f_scroll_top();
    let f_reset = ui.get_f_reset_filter();
    let f_clear = ui.get_f_clear_search();
    let (path, changed_hotkeys) = {
        let mut s = st.lock().unwrap();
        let prev_tabs = s.settings.tab_hotkeys_enabled;
        s.settings.theme = if dark { "dark".into() } else { "light".into() };
        s.settings.max_items = max_items;
        s.settings.max_days = max_days;
        s.settings.emoji_enabled = emoji_enabled;
        s.settings.extended_emoji = emoji_full;
        s.settings.tab_hotkeys_enabled = tab_hotkeys;
        s.settings.auto_start = f_auto;
        s.settings.silent_start = f_silent;
        s.settings.show_tray_icon = f_tray;
        s.settings.show_taskbar_icon = f_taskbar;
        s.settings.language = match f_lang {
            1 => "zh-TW".into(),
            2 => "en".into(),
            _ => "zh".into(),
        };
        s.settings.mica_enabled = f_mica;
        s.settings.mica_strength = (f_mica_strength.round() as i64).clamp(0, 100);
        s.settings.tray_icon_style = if f_tray_style == 1 {
            "gray".into()
        } else {
            "color".into()
        };
        s.settings.paste_trigger = if f_paste == 0 {
            "single".into()
        } else {
            "double".into()
        };
        s.settings.window_position = match f_wpos {
            0 => "follow".into(),
            1 => "remember".into(),
            _ => "center".into(),
        };
        s.settings.scroll_top_on_show = f_scroll;
        s.settings.reset_filter_on_show = f_reset;
        s.settings.clear_search_on_show = f_clear;
        s.settings.auto_start = f_auto;
        (s.paths.settings.clone(), prev_tabs != tab_hotkeys)
    };
    {
        let s = st.lock().unwrap();
        if let Err(e) = s.settings.save(&path) {
            crate::logging::error(&format!("save settings: {e}"));
            eprintln!("save settings: {e}");
        }
    }
    apply_theme(ui, dark);
    let _ = apply_mica_visual(ui, f_mica);
    ui.set_emoji_enabled(emoji_enabled);
    let new_lang = match f_lang {
        1 => "zh-TW",
        2 => "en",
        _ => "zh",
    };
    if old.3 != new_lang {
        let _ = slint::select_bundled_translation(lang_code(new_lang));
    }
    sync_tray_visible(f_tray);
    set_tray_gray(f_tray_style == 1);
    platform::set_taskbar_visible(platform::our_window(), f_taskbar);
    if old.2 != f_auto {
        apply_auto_start(f_auto);
    }
    if old.0 != max_items || old.1 != max_days {
        let s = st.lock().unwrap();
        let repo = s.repo.lock().unwrap();
        if let Err(e) = repo.prune(max_items, max_days) {
            eprintln!("prune: {e}");
        }
    }
    if changed_hotkeys {
        st.lock().unwrap().hotkeys = None; // 先释放旧注册，才能重注册相同主热键
        let weak = ui.as_weak();
        let svc = register_hotkeys(weak, st);
        st.lock().unwrap().hotkeys = svc;
    }
    toast(ui, st, "已保存");
}

pub fn run() -> anyhow::Result<()> {
    let paths = Paths::resolve();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    use std::hash::{Hash, Hasher};
    paths.root.hash(&mut h);
    if !platform::acquire_single_instance(&format!("ArpeggioRust-{:x}", h.finish())) {
        return Ok(());
    }
    crate::logging::init(&paths.root);
    crate::logging::info("single_instance_acquired");
    if dev_mode() {
        crate::logging::info("dev_mode=on (no hotkey hook, window always visible, topmost)");
    }
    let settings = Settings::load(&paths.settings);
    let key = load_or_create_key(&paths.key)?;
    let cipher = Cipher::new(&key)?;
    let repo = Repo::open(&paths.db, &paths.images, cipher)?;
    let repo = Arc::new(Mutex::new(repo));
    crate::logging::info("repo_opened");

    let emoji_data: EmojiData = serde_json::from_str(include_str!("../ui/emoji-data.json"))
        .unwrap_or(EmojiData {
            cats: vec!["全部".into()],
            entries: vec![],
        });

    if std::env::var_os("SLINT_BACKEND").is_none() {
        match slint::BackendSelector::new()
            .renderer_name("software".into())
            .select()
        {
            Ok(()) => crate::logging::info("renderer=software"),
            Err(e) => crate::logging::info(&format!("software renderer unavailable: {e}")),
        }
    }
    let ui = AppWindow::new().map_err(|e| anyhow::anyhow!("slint new: {e}"))?;
    crate::logging::info("ui_ready");
    ui.set_app_version(SharedString::from(format!(
        "v{} (Rust + Slint)",
        env!("CARGO_PKG_VERSION")
    )));
    if std::env::var("ARPEGGIO_SKIP_LANG").is_err() {
        let _ = slint::select_bundled_translation(lang_code(&settings.language));
    }
    let st = Arc::new(Mutex::new(State {
        paths: paths.clone(),
        settings: settings.clone(),
        repo: repo.clone(),
        items: Vec::new(),
        total: 0,
        selected_id: -1,
        filter: 0,
        keyword: String::new(),
        emoji_keyword: String::new(),
        page: PAGE_MAIN,
        topmost: dev_mode(),
        prev_hwnd: 0,
        hotkeys: None,
        thumb_cache: HashMap::new(),
        thumb_pending: HashSet::new(),
        thumb_failed: HashSet::new(),
        thumb_order: VecDeque::new(),
        thumb_tx: None,
        emoji: emoji_data.entries,
        emoji_cats: emoji_data.cats,
        emoji_cat: 0,
        emoji_skin: 0,
        list_page: 1,
        multi: Vec::new(),
        context_id: -1,
        note_id: -1,
        pending_action: String::new(),
        pending_delete: Vec::new(),
        drag_start: None,
        last_window_pos: None,
        last_space_at: None,
        space_token: 0,
        click_token: 0,
        skip_next_show_reset: false,
        item_geom: HashMap::new(),
        enter_anim: false,
        enter_done: false,
    }));

    {
        let (tx, rx) = std::sync::mpsc::channel::<ThumbJob>();
        st.lock().unwrap().thumb_tx = Some(tx);
        spawn_thumb_worker(rx, ui.as_weak(), st.clone());
    }

    fill_settings_ui(&ui, &settings, &paths);
    {
        // DWM 的 active Mica 已由 lParam=-1 的原生路径给出；失焦时兜底用真实前台状态
        // 把 Slint 的透明层切回不透明，确保 inactive 回退出现。
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let mut last = true;
            loop {
                std::thread::sleep(Duration::from_millis(120));
                let hwnd = platform::our_window();
                let active = hwnd != 0 && platform::foreground_hwnd() == hwnd;
                if active != last {
                    last = active;
                    let weak2 = weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak2.upgrade() {
                            ui.set_window_active(active);
                            ui.global::<Palette>().set_window_active(active);
                        }
                    });
                }
            }
        });
    }
    ui.set_page(PAGE_MAIN);
    ui.set_filter(0);
    ui.set_loading(false);
    fill_emoji(&ui, &st);

    // ---------- callbacks ----------
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_search_edited(move |text| {
            if let Some(ui) = weak.upgrade() {
                let page = {
                    let mut s = st.lock().unwrap();
                    if s.page == PAGE_EMOJI {
                        s.emoji_keyword = text.to_string();
                    } else {
                        s.keyword = text.to_string();
                    }
                    s.page
                };
                if page == PAGE_EMOJI {
                    fill_emoji(&ui, &st);
                } else {
                    reload(&ui, &st);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_clear_search(move || {
            if let Some(ui) = weak.upgrade() {
                let page = {
                    let mut s = st.lock().unwrap();
                    let p = s.page;
                    if p == PAGE_EMOJI {
                        s.emoji_keyword.clear();
                    } else {
                        s.keyword.clear();
                    }
                    p
                };
                ui.set_search_text(SharedString::default());
                if page == PAGE_EMOJI {
                    fill_emoji(&ui, &st);
                } else {
                    reload(&ui, &st);
                }
                ui.invoke_focus_search();
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_filter_clicked(move |idx| {
            if let Some(ui) = weak.upgrade() {
                let kw = {
                    let mut s = st.lock().unwrap();
                    s.filter = idx.clamp(0, 6) as usize;
                    s.page = PAGE_MAIN;
                    s.keyword.clone()
                };
                ui.set_search_text(SharedString::from(kw));
                ui.set_page(PAGE_MAIN);
                ui.set_filter(idx.clamp(0, 6));
                reload(&ui, &st);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_emoji_clicked(move || {
            if let Some(ui) = weak.upgrade() {
                let (enabled, kw) = {
                    let mut s = st.lock().unwrap();
                    s.page = PAGE_EMOJI;
                    (s.settings.emoji_enabled, s.emoji_keyword.clone())
                };
                if !enabled {
                    return;
                }
                ui.set_search_text(SharedString::from(kw));
                ui.set_page(PAGE_EMOJI);
                fill_emoji(&ui, &st);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_emoji_skin_clicked(move |idx| {
            if let Some(ui) = weak.upgrade() {
                if (0..=5).contains(&idx) {
                    st.lock().unwrap().emoji_skin = idx as usize;
                    fill_emoji(&ui, &st);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_emoji_cat_clicked(move |idx| {
            if let Some(ui) = weak.upgrade() {
                let n = {
                    let s = st.lock().unwrap();
                    s.emoji_cats.len()
                };
                if idx >= 0 && (idx as usize) < n {
                    st.lock().unwrap().emoji_cat = idx as usize;
                    fill_emoji(&ui, &st);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_emoji_picked(move |ch, paste| {
            if let Some(ui) = weak.upgrade() {
                if !clipboard::write_text(ch.as_str()) {
                    toast(&ui, &st, "复制失败");
                    return;
                }
                if !paste {
                    toast(&ui, &st, "已复制");
                    return;
                }
                let prev = { st.lock().unwrap().prev_hwnd };
                hide_panel(&ui, &st);
                if prev != 0 {
                    platform::activate_window(prev);
                }
                std::thread::sleep(Duration::from_millis(120));
                platform::simulate_ctrl_v();
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_hotkey_key(move |ctrl, shift, alt, meta, text| {
            if let Some(ui) = weak.upgrade() {
                let mut mods: Vec<String> = Vec::new();
                if ctrl {
                    mods.push("ctrl".into());
                }
                if shift {
                    mods.push("shift".into());
                }
                if alt {
                    mods.push("alt".into());
                }
                if meta {
                    mods.push("cmd".into());
                }
                if mods.is_empty() {
                    if text.as_str() == "\u{1b}" {
                        ui.set_recording_hotkey(false);
                    }
                    return;
                }
                let Some(key) = normalize_hotkey_text(text.as_str()) else {
                    return;
                };
                if parse_hotkey(&mods, &key).is_none() {
                    toast(&ui, &st, "不支持的快捷键");
                    return;
                }
                {
                    let mut s = st.lock().unwrap();
                    s.settings.hotkey_modifiers = mods.clone();
                    s.settings.hotkey_key = key.clone();
                    let _ = s.settings.save(&s.paths.settings);
                }
                ui.set_setting_hotkey(display_hotkey(&mods, &key).into());
                ui.set_recording_hotkey(false);
                st.lock().unwrap().hotkeys = None; // 先释放旧注册，避免重注册同 id 失败
                let svc = register_hotkeys(ui.as_weak(), &st);
                st.lock().unwrap().hotkeys = svc;
                toast(&ui, &st, "热键已更新");
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_list_near_end(move || {
            if let Some(ui) = weak.upgrade() {
                load_more(&ui, &st);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_item_ctrl_clicked(move |id| {
            if let Some(ui) = weak.upgrade() {
                let id = id as i64;
                let mut s = st.lock().unwrap();
                let sid = s.selected_id;
                if s.multi.is_empty() && sid > 0 && sid != id {
                    s.multi.push(sid);
                }
                if let Some(pos) = s.multi.iter().position(|x| *x == id) {
                    s.multi.remove(pos);
                    if s.multi.is_empty() {
                        s.selected_id = -1;
                    } else {
                        s.selected_id = *s.multi.last().unwrap();
                    }
                } else {
                    s.multi.push(id);
                    s.selected_id = id;
                }
                drop(s);
                render_items(&ui, &st);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_item_context_menu(move |id, x, y, ctrl| {
            if let Some(ui) = weak.upgrade() {
                open_context_menu(&ui, &st, id as i64, x, y, ctrl);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_ctx_action(move |action| {
            if let Some(ui) = weak.upgrade() {
                let id = { st.lock().unwrap().context_id };
                match action.as_str() {
                    "close" => {
                        ui.set_ctx_visible(false);
                    }
                    "paste" => {
                        ui.set_ctx_visible(false);
                        if id > 0 {
                            paste_item(&ui, &st, id);
                        }
                    }
                    "copy" => {
                        ui.set_ctx_visible(false);
                        if id > 0 {
                            copy_item(&ui, &st, id);
                        }
                    }
                    "detail" => {
                        ui.set_ctx_visible(false);
                        if id > 0 {
                            details_for(&ui, &st, id);
                        }
                    }
                    "note" => {
                        if let Some(it) = current_item(&st, id) {
                            st.lock().unwrap().note_id = id;
                            ui.set_note_id(id as i32);
                            ui.set_note_text(it.note.clone().into());
                            ui.set_ctx_visible(false);
                            ui.set_note_visible(true);
                            ui.invoke_focus_note();
                        }
                    }
                    "favorite" => {
                        ui.set_ctx_visible(false);
                        toggle_favorite(&ui, &st, id);
                    }
                    "pin" => {
                        ui.set_ctx_visible(false);
                        toggle_pin(&ui, &st, id);
                    }
                    "save-image" => {
                        ui.set_ctx_visible(false);
                        ui.invoke_save_image(id as i32);
                    }
                    "reveal" => {
                        ui.set_ctx_visible(false);
                        ui.invoke_reveal_file(id as i32);
                    }
                    "open-link" => {
                        ui.set_ctx_visible(false);
                        ui.invoke_open_link(id as i32);
                    }
                    "delete" => {
                        let ids = {
                            let s = st.lock().unwrap();
                            if s.multi.len() > 1 {
                                s.multi.clone()
                            } else {
                                vec![id]
                            }
                        };
                        ask_delete(&ui, &st, ids);
                    }
                    _ => {
                        ui.set_ctx_visible(false);
                    }
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_confirm_ok(move || {
            if let Some(ui) = weak.upgrade() {
                let (action, ids) = {
                    let mut s = st.lock().unwrap();
                    let a = s.pending_action.clone();
                    let ids = std::mem::take(&mut s.pending_delete);
                    s.pending_action.clear();
                    (a, ids)
                };
                ui.set_confirm_visible(false);
                match action.as_str() {
                    "delete" => do_delete_ids(&ui, &st, &ids),
                    "clear-history" => {
                        {
                            let s = st.lock().unwrap();
                            let repo = s.repo.lock().unwrap();
                            let _ = repo.clear_non_kept();
                        }
                        {
                            let mut s = st.lock().unwrap();
                            s.selected_id = -1;
                            s.thumb_cache.clear();
                            clear_thumb_view_cache();
                            s.multi.clear();
                        }
                        reload(&ui, &st);
                        toast(&ui, &st, "已清空");
                    }
                    _ => {}
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_confirm_cancel(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_confirm_visible(false);
                let mut s = st.lock().unwrap();
                s.pending_action.clear();
                s.pending_delete.clear();
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_note_save(move || {
            if let Some(ui) = weak.upgrade() {
                let id = { st.lock().unwrap().note_id };
                let text = ui.get_note_text().trim().to_string();
                {
                    let s = st.lock().unwrap();
                    let repo = s.repo.lock().unwrap();
                    if let Err(e) = repo.set_note(id, &text) {
                        eprintln!("note {id}: {e}");
                    }
                }
                ui.set_note_visible(false);
                reload(&ui, &st);
                toast(&ui, &st, "备注已保存");
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_note_cancel(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_note_visible(false);
                let _ = &st;
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_window_drag_start(move || {
            if weak.upgrade().is_some() {
                let hwnd = platform::our_window();
                let cur = platform::get_cursor_pos();
                let Some(org) = platform::window_origin(hwnd) else {
                    return;
                };
                {
                    let mut s = st.lock().unwrap();
                    if s.drag_start.is_some() {
                        return;
                    }
                    s.drag_start = Some((cur, org));
                }
                let st2 = st.clone();
                // 不阻塞 Slint 事件循环：后台按 120Hz 读取鼠标位置移动窗口，松开左键自然结束。
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_millis(8));
                        if !platform::left_mouse_down() {
                            break;
                        }
                        let (cx, cy) = platform::get_cursor_pos();
                        platform::move_window(hwnd, org.0 + (cx - cur.0), org.1 + (cy - cur.1));
                    }
                    let mut s = st2.lock().unwrap();
                    s.drag_start = None;
                    if s.settings.window_position == "remember" {
                        s.last_window_pos = platform::window_origin(hwnd);
                    }
                });
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_window_drag_end(move || {
            if weak.upgrade().is_some() {
                let hwnd = platform::our_window();
                let mut s = st.lock().unwrap();
                s.drag_start = None;
                if s.settings.window_position == "remember" {
                    s.last_window_pos = platform::window_origin(hwnd);
                }
            }
        });
    }
    {
        let st = st.clone();
        ui.on_item_layout(move |id, y, h| {
            st.lock().unwrap().item_geom.insert(id as i64, (y, h));
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_item_clicked(move |id| {
            if let Some(ui) = weak.upgrade() {
                let (single, token) = {
                    let mut s = st.lock().unwrap();
                    s.selected_id = id as i64;
                    s.multi.clear();
                    s.click_token = s.click_token.wrapping_add(1);
                    (s.settings.paste_trigger == "single", s.click_token)
                };
                render_items(&ui, &st);
                if single {
                    // 旧版：单击延迟 250ms，让双击可以抢占取消，避免单机模式下双击粘贴两次。
                    let weak2 = ui.as_weak();
                    let stc = st.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(250));
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = weak2.upgrade() {
                                let ok = {
                                    let s = stc.lock().unwrap();
                                    s.click_token == token && s.selected_id == id as i64
                                };
                                if ok {
                                    paste_item(&ui, &stc, id as i64);
                                }
                            }
                        });
                    });
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_item_double_clicked(move |id| {
            if let Some(ui) = weak.upgrade() {
                {
                    let mut s = st.lock().unwrap();
                    s.selected_id = id as i64;
                    s.multi.clear();
                    s.click_token = s.click_token.wrapping_add(1);
                }
                render_items(&ui, &st);
                paste_item(&ui, &st, id as i64);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_copy_item(move |id| {
            if let Some(ui) = weak.upgrade() {
                copy_item(&ui, &st, id as i64);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_favorite_item(move |id| {
            if let Some(ui) = weak.upgrade() {
                toggle_favorite(&ui, &st, id as i64);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_delete_item(move |id| {
            if let Some(ui) = weak.upgrade() {
                ask_delete(&ui, &st, vec![id as i64]);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_save_image(move |id| {
            if let Some(ui) = weak.upgrade() {
                let res = {
                    let s = st.lock().unwrap();
                    let repo = s.repo.lock().unwrap();
                    repo.get_content(id as i64)
                };
                if let Ok((_, data)) = res {
                    let dir = dirs::picture_dir().unwrap_or_else(|| {
                        let s = st.lock().unwrap();
                        s.paths.root.clone()
                    });
                    let name = format!(
                        "Arpeggio-{}.png",
                        chrono::Local::now().format("%Y%m%d-%H%M%S")
                    );
                    let default_file = dir.join(name);
                    let Some(fp) = choose_save_path(
                        &ui,
                        &default_file.to_string_lossy(),
                        &[("PNG", "*.png"), ("All files", "*.*")],
                        "png",
                        "保存图片",
                    ) else {
                        return;
                    };
                    let lang = { st.lock().unwrap().settings.language.clone() };
                    match std::fs::write(&fp, &data) {
                        Ok(_) => show_toast(
                            &ui,
                            &crate::i18n::save_image_ok(&lang, &fp.display().to_string()),
                        ),
                        Err(e) => {
                            show_toast(&ui, &crate::i18n::save_image_err(&lang, &e.to_string()))
                        }
                    }
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_open_link(move |id| {
            if let Some(ui) = weak.upgrade() {
                let res = {
                    let s = st.lock().unwrap();
                    let repo = s.repo.lock().unwrap();
                    repo.get_content(id as i64)
                };
                if let Ok((_, data)) = res {
                    let url = String::from_utf8_lossy(&data).to_string();
                    let _ = open::that(url);
                    let _ = &ui;
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_reveal_file(move |id| {
            if let Some(ui) = weak.upgrade() {
                let res = {
                    let s = st.lock().unwrap();
                    let repo = s.repo.lock().unwrap();
                    repo.get_content(id as i64)
                };
                if let Ok((_, data)) = res {
                    let text = String::from_utf8_lossy(&data).to_string();
                    if let Some(first) = text.lines().next() {
                        let _ = std::process::Command::new("explorer")
                            .args([format!("/select,{}", first)])
                            .spawn();
                    }
                }
                let _ = &ui;
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_toggle_topmost(move || {
            if let Some(ui) = weak.upgrade() {
                let v = {
                    let mut s = st.lock().unwrap();
                    s.topmost = !s.topmost;
                    s.topmost
                };
                ui.set_topmost(v);
                platform::set_topmost(platform::our_window(), v);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_open_settings(move || {
            if let Some(ui) = weak.upgrade() {
                let s = st.lock().unwrap();
                fill_settings_ui(&ui, &s.settings, &s.paths);
                drop(s);
                st.lock().unwrap().page = PAGE_SETTINGS;
                ui.set_settings_tab(0);
                ui.set_page(PAGE_SETTINGS);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_close_settings(move || {
            if let Some(ui) = weak.upgrade() {
                close_settings_or_page(&ui, &st);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        {
            let weak = ui.as_weak();
            let st = st.clone();
            ui.on_check_update(move || {
                if weak.upgrade().is_none() || UPDATE_CHECKING.swap(true, Ordering::SeqCst) {
                    return;
                }
                let lang = { st.lock().unwrap().settings.language.clone() };
                if let Some(ui) = weak.upgrade() {
                    ui.set_update_checking(true);
                    ui.set_update_status(SharedString::default());
                    ui.set_update_has_new(false);
                }
                let weak = weak.clone();
                std::thread::spawn(move || {
                    let result = check_latest_release();
                    let _ = slint::invoke_from_event_loop(move || {
                        UPDATE_CHECKING.store(false, Ordering::SeqCst);
                        if let Some(ui) = weak.upgrade() {
                            ui.set_update_checking(false);
                            match result {
                                Ok(Some((tag, url))) => {
                                    ui.set_update_status(
                                        crate::i18n::update_available(&lang, &tag).into(),
                                    );
                                    ui.set_update_url(SharedString::from(url));
                                    ui.set_update_has_new(true);
                                }
                                Ok(None) => ui.set_update_status(
                                    crate::i18n::update_up_to_date(&lang).into(),
                                ),
                                Err(e) => {
                                    eprintln!("update check: {e}");
                                    ui.set_update_status(crate::i18n::update_failed(&lang).into());
                                }
                            }
                        }
                    });
                });
            });
        }
        {
            let weak = ui.as_weak();
            ui.on_open_update(move || {
                if let Some(ui) = weak.upgrade() {
                    let url = ui.get_update_url().to_string();
                    if !url.is_empty() {
                        let _ = open::that(url);
                    }
                }
            });
        }
        ui.on_key_action(move |k| {
            if let Some(ui) = weak.upgrade() {
                handle_key(&ui, &st, k.as_str());
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_toggle_theme(move || {
            if let Some(ui) = weak.upgrade() {
                let v = ui.get_setting_dark();
                let mut s = st.lock().unwrap();
                s.settings.theme = if v { "dark".into() } else { "light".into() };
                let _ = s.settings.save(&s.paths.settings);
                drop(s);
                apply_theme(&ui, v);
                let mica = st.lock().unwrap().settings.mica_enabled;
                let _ = apply_mica_visual(&ui, mica);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_settings_save(move || {
            if let Some(ui) = weak.upgrade() {
                save_settings_from_ui(&ui, &st);
                let s = st.lock().unwrap();
                fill_settings_ui(&ui, &s.settings, &s.paths);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_setting_number_commit(move |which, text| {
            if let Some(ui) = weak.upgrade() {
                commit_setting_number(&ui, &st, which, text);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st = st.clone();
        ui.on_clear_history(move || {
            if let Some(ui) = weak.upgrade() {
                {
                    let mut s = st.lock().unwrap();
                    s.pending_action = "clear-history".into();
                    s.pending_delete.clear();
                }
                let lang = { st.lock().unwrap().settings.language.clone() };
                ui.set_confirm_message(
                    crate::i18n::tr(&lang, "确定要清空所有非收藏的历史记录吗？此操作无法恢复。")
                        .into(),
                );
                ui.set_confirm_visible(true);
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_clear_toast(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_toast(SharedString::default());
            }
        });
    }

    // ---------- system tray ----------
    let tray = AppTray::new().map_err(|e| anyhow::anyhow!("tray: {e}"))?;
    crate::logging::info("tray_created");
    {
        let weak = ui.as_weak();
        let st2 = st.clone();
        tray.on_show_requested(move || {
            if let Some(ui) = weak.upgrade() {
                if ui.window().is_visible() {
                    platform::activate_window(platform::our_window());
                    ui.invoke_focus_search();
                } else {
                    show_panel(&ui, &st2);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let st2 = st.clone();
        tray.on_settings_requested(move || {
            if let Some(ui) = weak.upgrade() {
                if !ui.window().is_visible() {
                    show_panel(&ui, &st2);
                }
                let s = st2.lock().unwrap();
                fill_settings_ui(&ui, &s.settings, &s.paths);
                drop(s);
                st2.lock().unwrap().page = PAGE_SETTINGS;
                ui.set_page(PAGE_SETTINGS);
            }
        });
    }
    tray.on_quit_requested(move || {
        let _ = slint::quit_event_loop();
    });
    tray.set_gray(settings.tray_icon_style == "gray");
    TRAY_HANDLE.with(|cell| {
        *cell.borrow_mut() = Some(tray);
    });
    sync_tray_visible(settings.show_tray_icon);

    // ---------- hotkeys ----------
    let hk = register_hotkeys(ui.as_weak(), &st);
    st.lock().unwrap().hotkeys = hk;
    crate::logging::info(if dev_mode() {
        "hotkeys_skipped (dev_mode)"
    } else {
        "hotkeys_registered"
    });

    crate::logging::info("clipboard_listener_starting");
    // ---------- clipboard watcher（事件驱动：AddClipboardFormatListener） ----------
    {
        let weak = ui.as_weak();
        let st_w = st.clone();
        clipboard::spawn_listener(move || {
            if clipboard::should_suppress() {
                return;
            }
            if let Some(cap) = clipboard::capture() {
                let repo = {
                    let s = st_w.lock().unwrap();
                    s.repo.clone()
                };
                let saved = {
                    let repo = repo.lock().unwrap();
                    repo.save_capture(
                        &cap.kind,
                        cap.content,
                        &cap.preview,
                        cap.size,
                        cap.char_count,
                        &cap.language,
                    )
                };
                if saved.is_ok() {
                    let w = weak.clone();
                    let st_ui = st_w.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = w.upgrade() {
                            if ui.get_page() == PAGE_MAIN {
                                reload(&ui, &st_ui);
                            }
                        }
                    });
                }
            }
        });
    }

    // ---------- focus watch (auto-hide on blur; only polls while visible) ----------
    {
        let weak = ui.as_weak();
        let st_f = st.clone();
        std::thread::spawn(move || {
            let mut away = 0u8;
            let mut ever_seen = false;
            loop {
                std::thread::sleep(Duration::from_millis(100));
                if !WINDOW_VISIBLE.load(Ordering::SeqCst) {
                    away = 0;
                    continue;
                }
                let topmost = st_f.lock().unwrap().topmost;
                let no_autohide = std::env::var("ARPEGGIO_NO_AUTOHIDE")
                    .map(|v| !v.is_empty())
                    .unwrap_or(false);
                if topmost || no_autohide || DIALOG_OPEN.load(Ordering::SeqCst) || dev_mode() {
                    away = 0;
                    continue;
                }
                let hwnd = platform::our_window();
                if hwnd == 0 {
                    continue;
                }
                if platform::foreground_hwnd() == hwnd {
                    away = 0;
                    ever_seen = true;
                    continue;
                }
                if !ever_seen {
                    continue;
                }
                away += 1;
                if away >= 2 {
                    away = 0;
                    let w = weak.clone();
                    let st2 = st_f.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = w.upgrade() {
                            hide_panel(&ui, &st2);
                        }
                    });
                }
            }
        });
    }

    // ---------- initial load / show ----------
    reload(&ui, &st);
    if !settings.silent_start || dev_mode() {
        let w = ui.as_weak();
        let st2 = st.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = w.upgrade() {
                show_panel(&ui, &st2);
            }
        });
    } else {
        ui.set_search_text(SharedString::default());
    }

    // 使用 run_event_loop_until_quit：隐藏窗口后（托盘常驻语义）事件循环仍然存活。
    slint::run_event_loop_until_quit().map_err(|e| anyhow::anyhow!("slint run: {e}"))?;
    crate::logging::info("event_loop_exit");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{decode_image_rgba, looks_like_svg, version_gt};

    #[test]
    fn version_compare() {
        assert!(version_gt("0.2.0", "0.1.2"));
        assert!(version_gt("v0.1.10", "0.1.2"));
        assert!(version_gt("1.0.0", "0.9.9"));
        assert!(!version_gt("v0.1.2", "0.1.2"));
        assert!(!version_gt("0.1.2-beta", "0.1.2"));
        assert!(!version_gt("0.1.1", "0.1.2"));
    }

    #[test]
    fn svg_preview_uses_content_sniffing_and_resizes() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#ff0000"/></svg>"##;
        assert!(looks_like_svg(svg));
        let (w, h, rgba) = decode_image_rgba(svg, 20).unwrap();
        assert!((w, h) == (20, 10));
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(rgba[0] > 240 && rgba[1] < 16 && rgba[2] < 16 && rgba[3] == 255);
    }

    #[test]
    fn raster_image_is_decoded_by_bytes_not_extension() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert!(!looks_like_svg(&png));
        let (w, h, rgba) = decode_image_rgba(&png, 100).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(&rgba[..4], &[10, 20, 30, 255]);
    }
}
