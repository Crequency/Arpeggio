use crate::clipboard;
use crate::config::{Paths, Settings};
use crate::crypto::{load_or_create_key, Cipher};
use crate::highlight;
use crate::hotkey::{parse_hotkey, spawn_hotkeys, HotkeyService, HotkeySpec};
use crate::platform;
use crate::storage::{meta_parts_lang, ClipItem, ListQuery, ListResult, Repo};
use crate::{AppTray, AppWindow, EmojiRow, ItemGroupView, ItemView, Palette};
use serde::Deserialize;
use slint::{ComponentHandle, Image, Model, ModelRc, ModelTracker, SharedString, VecModel, Weak};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PAGE_MAIN: i32 = 0;
const PAGE_EMOJI: i32 = 1;
const PAGE_SETTINGS: i32 = 2;

static WINDOW_VISIBLE: AtomicBool = AtomicBool::new(false);
static DEV_MODE: AtomicBool = AtomicBool::new(false);
static LIST_LOADING_MORE: AtomicBool = AtomicBool::new(false);
static THUMB_BUDGET_WARNED: AtomicBool = AtomicBool::new(false);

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
    /// slint::Image 不是 Send，不能放进跨线程共享的 State。解码后的缩略图（RGBA8）
    /// 只在 UI 线程保留这一份，按像素字节数限额做 LRU。Image 的 clone 共享底层像素
    /// 缓冲，所以窗口模型和详情占位拿到的都是同一份像素的共享引用。
    static THUMB_CACHE: RefCell<ByteBudgetCache<Image>> =
        RefCell::new(ByteBudgetCache::new(THUMB_BUDGET_BYTES));
    static VIRTUAL_LIST: RefCell<VirtualWindow> = RefCell::new(VirtualWindow { groups: Vec::new(), start: 0, end: 0 });
    /// 纯 UI 状态（多选集合 / 收藏星标）的当前快照。每次把窗口送进 Slint 前用它
    /// 校正 ItemView 的局部字段，选择变化因此不需要重建 groups。
    static UI_FLAGS: RefCell<UiFlags> = RefCell::new(UiFlags::default());
    /// 最近一次整表渲染使用的语言。语言切换不触发 reload；增量追加前若发现签名
    /// 不一致就回退全量重建，避免前缀文案与新页文案混用。
    static LAYOUT_LANG: RefCell<Option<String>> = RefCell::new(None);
    /// apply_virtual_window 回写被夹紧的 main-scroll-y 会触发 viewport_scrolled
    /// 同步重入；同一次回写期间用它让重入的 apply_virtual_window 立即返回，
    /// 由外层按夹紧后的 y 完成窗口更新，避免重复 set_groups / 重入借用 RefCell。
    static SCROLL_WRITEBACK: Cell<bool> = Cell::new(false);
}

/// 置位线程本地重入标记的 RAII 守卫：离开作用域（含 panic）自动清零。
struct ThreadFlagGuard<'a>(&'a Cell<bool>);

impl Drop for ThreadFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

fn clear_thumb_cache() {
    THUMB_CACHE.with(|cache| cache.borrow_mut().clear());
}

fn thumb_cached(id: i64) -> bool {
    THUMB_CACHE.with(|cache| cache.borrow().contains(id))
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

/// 缩略图任务的图片来源。
///
/// image 行的路径是明文列，UI 线程可以直接带过来；file 行的图片路径存在加密的
/// content 列里，必须读库 + 解密才能拿到 —— 这一步只能由 worker 做，UI 线程
/// 不允许在持有 State 锁时做这类 IO（滚动进入新窗口会抢 Repo 锁卡住 UI）。
#[derive(Clone)]
enum ThumbSource {
    /// 路径已知（image 行）。
    Path(String),
    /// 只有条目 id，由 worker 读库解密后解析路径（file 行）。
    ClipId(i64),
}

#[derive(Clone)]
pub(crate) struct ThumbJob {
    id: i64,
    source: ThumbSource,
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
    /// 缩略图像素只在 UI 线程的 THUMB_CACHE；State 里只保留解码任务的元数据。
    pub thumb_pending: HashSet<i64>,
    pub thumb_failed: HashSet<i64>,
    pub thumb_tx: Option<std::sync::mpsc::Sender<ThumbJob>>,
    pub emoji: Vec<EmojiEntry>,
    pub emoji_cats: Vec<String>,
    pub emoji_cat: usize,
    pub emoji_skin: usize,
    pub list_page: usize,
    /// 每次列表重载请求递增；后台查询结果必须与当前值一致才允许写回。
    pub reload_gen: u64,
    /// 是否有后台列表查询在飞（只在 UI 线程读写）。
    reload_in_flight: bool,
    /// 在飞期间又收到的重载请求，完成回调需要按最新参数补发一次。
    reload_pending: bool,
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

/// 缩略图像素（RGBA8，w*h*4 字节）的唯一常驻缓存预算。
/// 只统计解码后的像素数据；Slint 后端上传纹理时的临时副本不在这个预算归口里。
const THUMB_BUDGET_BYTES: usize = 24 * 1024 * 1024;

/// 一张解码后的缩略图按 Image 尺寸计算的像素字节数（RGBA8 每像素 4 字节）。
fn thumb_image_bytes(w: u32, h: u32) -> usize {
    (w as usize).saturating_mul(h as usize).saturating_mul(4)
}

struct CacheEntry<V> {
    value: V,
    bytes: usize,
}

/// 按像素字节数限额的 LRU 缓存。
///
/// Image 的 clone 共享底层像素缓冲，缓存只在这里持有一份常驻强引用；
/// 完整列表的 groups 与根 items 模型不保存 Image，可见窗口在 hydration 时
/// 从缓存取并 touch。protected 是当前可见窗口的 id，不参与淘汰，避免把正在
/// 显示的缩略图清掉。若可见窗口本身就超过预算，允许暂时超预算，等窗口移走
/// 后的 trim 再归还预算。
struct ByteBudgetCache<V> {
    entries: HashMap<i64, CacheEntry<V>>,
    /// 最近使用顺序：队首最旧，队尾最新。
    order: VecDeque<i64>,
    total_bytes: usize,
    budget_bytes: usize,
}

impl<V> ByteBudgetCache<V> {
    fn new(budget_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
            budget_bytes,
        }
    }

    fn contains(&self, id: i64) -> bool {
        self.entries.contains_key(&id)
    }

    fn touch(&mut self, id: i64) {
        if let Some(pos) = self.order.iter().position(|x| *x == id) {
            self.order.remove(pos);
            self.order.push_back(id);
        }
    }

    /// 读取并标记为最近使用。淘汰后的 id 就是普通 cache miss，可以重新 insert。
    fn get(&mut self, id: i64) -> Option<&V> {
        if !self.entries.contains_key(&id) {
            return None;
        }
        self.touch(id);
        self.entries.get(&id).map(|entry| &entry.value)
    }

    fn remove(&mut self, id: i64) -> Option<V> {
        if let Some(pos) = self.order.iter().position(|x| *x == id) {
            self.order.remove(pos);
        }
        let entry = self.entries.remove(&id)?;
        self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
        Some(entry.value)
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.total_bytes = 0;
    }

    /// 插入/更新一条并按 MRU 排序，然后把非 protected 的最久未用条目逐出到预算内。
    /// 返回被逐出的 id（调用方不需要额外清理索引；缓存成员资格是“已就绪”的唯一依据）。
    fn insert(&mut self, id: i64, value: V, bytes: usize, protected: &HashSet<i64>) -> Vec<i64> {
        if let Some(old) = self.entries.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
            if let Some(pos) = self.order.iter().position(|x| *x == id) {
                self.order.remove(pos);
            }
        }
        self.entries.insert(id, CacheEntry { value, bytes });
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.order.push_back(id);
        self.trim(protected)
    }

    /// 在不动 protected 条目的前提下淘汰最久未用的条目，直到满足预算或没有可淘汰项。
    fn trim(&mut self, protected: &HashSet<i64>) -> Vec<i64> {
        let mut evicted = Vec::new();
        let mut i = 0;
        while self.total_bytes > self.budget_bytes && i < self.order.len() {
            let id = self.order[i];
            if protected.contains(&id) {
                i += 1;
                continue;
            }
            self.order.remove(i);
            if let Some(entry) = self.entries.remove(&id) {
                self.total_bytes = self.total_bytes.saturating_sub(entry.bytes);
                evicted.push(id);
            }
        }
        evicted
    }
}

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

fn spawn_thumb_worker(
    rx: std::sync::mpsc::Receiver<ThumbJob>,
    weak: Weak<AppWindow>,
    st: Arc<Mutex<State>>,
    repo: Arc<Mutex<Repo>>,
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
            // 先把需要读库的 file 行解析成实际图片路径。Repo 锁只在这一次批量解析里
            // 持有，解析完立刻释放；下面的解码（可能很慢）绝不持任何锁。
            // 解析失败与解码失败语义一致：id 进 thumb_failed，窗口变化不会反复重试。
            let needs_repo = jobs
                .iter()
                .any(|j| matches!(&j.source, ThumbSource::ClipId(_)));
            let paths: Vec<Option<String>> = if needs_repo {
                let repo = repo.lock().unwrap();
                jobs.iter()
                    .map(|j| match &j.source {
                        ThumbSource::Path(p) => Some(p.clone()),
                        ThumbSource::ClipId(id) => file_image_path_from_repo(&repo, *id),
                    })
                    .collect()
            } else {
                jobs.iter()
                    .map(|j| match &j.source {
                        ThumbSource::Path(p) => Some(p.clone()),
                        ThumbSource::ClipId(_) => None,
                    })
                    .collect()
            };
            let mut results = Vec::new();
            let mut failed = Vec::new();
            // 一批最多 4 张图，并行解码（均继承 worker 的 BelowNormal 优先级）。
            std::thread::scope(|scope| {
                let handles: Vec<_> = jobs
                    .iter()
                    .zip(paths.iter())
                    .map(|(job, path)| {
                        let persist = job.persist;
                        scope.spawn(move || {
                            platform::lower_current_thread_priority();
                            path.as_deref().and_then(|p| load_thumb_pixels(p, persist))
                        })
                    })
                    .collect();
                for (job, handle) in jobs.iter().zip(handles) {
                    match handle.join() {
                        Ok(Some(v)) => results.push((job.id, v)),
                        _ => failed.push(job.id),
                    }
                }
            });
            // 解码结果不写 State：raw 通过事件循环送回 UI 线程，在那里转成 slint::Image
            // 插入唯一的 THUMB_CACHE。跨线程只传 Vec<u8>，Image 始终留在 UI 线程。
            // 每批独立投递，不再用全局 bool 合并（否则后到批次的结果会被丢弃）。
            let weak2 = weak.clone();
            let st2 = st.clone();
            let job_ids: Vec<i64> = jobs.iter().map(|job| job.id).collect();
            if slint::invoke_from_event_loop(move || {
                if let Some(ui) = weak2.upgrade() {
                    apply_thumb_results(&ui, &st2, results, failed);
                } else {
                    let mut s = st2.lock().unwrap();
                    for id in job_ids {
                        s.thumb_pending.remove(&id);
                    }
                    for id in failed {
                        s.thumb_pending.remove(&id);
                        s.thumb_failed.insert(id);
                    }
                }
            })
            .is_err()
            {
                // 事件循环已退出：只清理 pending，进程随后结束。
                let mut s = st.lock().unwrap();
                for job in &jobs {
                    s.thumb_pending.remove(&job.id);
                }
            }
        }
    });
}

/// Worker 解码结果回到 UI 线程：更新 pending/failed 元数据，把 raw 转成
/// slint::Image 插入唯一的 THUMB_CACHE；raw 随本次调用结束释放。
fn apply_thumb_results(
    ui: &AppWindow,
    st: &Arc<Mutex<State>>,
    results: Vec<(i64, (u32, u32, Vec<u8>))>,
    failed: Vec<i64>,
) {
    let mut accepted: Vec<(i64, (u32, u32, Vec<u8>))> = Vec::new();
    {
        let mut s = st.lock().unwrap();
        for id in failed {
            s.thumb_pending.remove(&id);
            s.thumb_failed.insert(id);
        }
        for (id, raw) in results {
            s.thumb_pending.remove(&id);
            // 结果回来前条目已删除/列表已换：不能把已删除条目重新塞回缓存。
            // 仍在同一份 s.items 里的条目（即使已滚出可见窗口）照常缓存。
            if !s.items.iter().any(|it| it.id == id) {
                continue;
            }
            s.thumb_failed.remove(&id);
            accepted.push((id, raw));
        }
    }
    if accepted.is_empty() {
        return;
    }
    let protected = visible_window_ids();
    THUMB_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        for (id, (w, h, raw)) in accepted {
            let image = image_from_rgba(w, h, &raw);
            cache.insert(id, image, thumb_image_bytes(w, h), &protected);
            // raw 在这里释放；缓存里只留 Image 共享的像素缓冲。
        }
    });
    refresh_visible_thumb_views(ui, st);
}

fn make_view(
    it: &ClipItem,
    has_thumb: bool,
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
    // 完整列表侧模型不保存 Image：可见窗口由 hydrate_window_thumbs 从唯一缓存
    // 填充，这样淘汰后的像素缓冲才能真的被释放。
    let thumb = Image::default();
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

/// 文本/代码连续块每块最多这么多行；图片连续块每块最多 2 个网格行。
const TEXT_CHUNK: usize = 8;
const IMAGE_CHUNK_ROWS: usize = 2;

/// 根 `items` 属性只被 Slint 用来判断 `.length`（空态/列表可见性）；真正的数据
/// 在 VIRTUAL_LIST 的 side-model 里。这里只实现行数，避免整表/分页都生成一份
/// 全量 ItemView 的 VecModel。
struct ItemCountModel {
    len: usize,
}

impl Model for ItemCountModel {
    type Data = ItemView;

    fn row_count(&self) -> usize {
        self.len
    }

    fn row_data(&self, _row: usize) -> Option<ItemView> {
        None
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
}

fn item_count_model(len: usize) -> ModelRc<ItemView> {
    ModelRc::new(ItemCountModel { len })
}

/// 分页追加时，旧列表里从哪一项开始可能因新页而改变：
/// - 追加同 kind 的文本/代码：只有末尾 chunk 及其之后的项受影响（chunk 从原 run 起点每
///   TEXT_CHUNK 条切，前一块的 round_bottom/gap_bottom 也可能因此改变）；
/// - 追加同 kind 的图片：整个末尾图片 run 的 `image_grid_layout` 列数/卡片宽度依赖
///   run 总长度，整段重排；
/// - 其他情况（kind 不同、不可成组的 kind）：旧项不变，只需追加新项。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct AppendPlan {
    from: usize,
    /// 重建起点落在既有文本 run 中间（不是该 run 的首个 chunk），首块 round_top
    /// 必须沿用原 run 的 false。
    continues_text_run: bool,
}

fn plan_incremental_append(old: &[ClipItem], appended: &[ClipItem]) -> Option<AppendPlan> {
    let last = old.last()?;
    let first_new = appended.first()?;
    let last_kind = last.kind.as_str();
    let groupable = matches!(last_kind, "text" | "code" | "image");
    if !groupable || first_new.kind.as_str() != last_kind {
        return Some(AppendPlan {
            from: old.len(),
            continues_text_run: false,
        });
    }
    let mut run_start = old.len() - 1;
    while run_start > 0 && old[run_start - 1].kind.as_str() == last_kind {
        run_start -= 1;
    }
    let run_len = old.len() - run_start;
    if last_kind == "image" {
        return Some(AppendPlan {
            from: run_start,
            continues_text_run: false,
        });
    }
    // 文本/代码 run 从 run 起点按 TEXT_CHUNK 切块；只有最后一块可能被追加拉长/改变。
    let last_chunk_start = run_start + ((run_len - 1) / TEXT_CHUNK) * TEXT_CHUNK;
    Some(AppendPlan {
        from: last_chunk_start,
        continues_text_run: last_chunk_start > run_start,
    })
}

/// 由 item 下标找到对应的 group 边界：返回第一个 item 下标等于 `from` 的 group 索引
/// （`from` 等于总 item 数时返回 groups.len()）。落在 group 中间返回 None。
fn group_cut_at_item(groups: &[ItemGroupView], from: usize) -> Option<usize> {
    let mut count = 0usize;
    for (i, g) in groups.iter().enumerate() {
        if count == from {
            return Some(i);
        }
        count += g.items.row_count();
    }
    if count == from {
        Some(groups.len())
    } else {
        None
    }
}

/// 旧窗口（`window_end` 为 exclusive end，group 下标）是否覆盖到本次要重建的
/// 后缀起点 `cut`。覆盖了就必须强制重发窗口模型；否则窗口仍是有效前缀。
fn window_needs_resend(window_end: usize, cut: usize) -> bool {
    window_end > cut
}

/// 增量追加可复用前缀的必要条件：前缀内 file 行的 image_thumb 占位必须仍与
/// 缓存一致（缩略图有无会改行高与几何）。`cached` 由调用方注入，生产路径传
/// THUMB_CACHE，单测可传假缓存。返回 true 表示前缀布局已漂移、必须回退全量。
fn prefix_layout_drift(groups: &[ItemGroupView], cut: usize, cached: impl Fn(i64) -> bool) -> bool {
    for g in groups.iter().take(cut) {
        for k in 0..g.items.row_count() {
            let Some(it) = g.items.row_data(k) else {
                return true;
            };
            if it.kind == "file" && it.image_thumb != cached(it.id as i64) {
                return true;
            }
        }
    }
    false
}

/// 按既有规则把 ItemView 切成 ListView 的 group：文本/代码每 8 条一块，图片整段按
/// image_grid_layout 定列数与卡片宽度后每 cols*2 条一块，其余单条成组。
/// `first_run_continues` 只在增量重建“从某个文本/代码 run 中间开始”的后缀时为 true，
/// 用来把首个 chunk 的 round_top 设为 false，避免把它误认成整个 run 的首块。
fn build_groups(
    views: &[ItemView],
    group_kinds: &[&'static str],
    first_run_continues: bool,
) -> Vec<ItemGroupView> {
    debug_assert_eq!(views.len(), group_kinds.len());
    let mut groups: Vec<ItemGroupView> = Vec::new();
    let mut gi = 0usize;
    while gi < views.len() {
        let gk = group_kinds[gi];
        let gj = if gk == "single" {
            gi + 1
        } else {
            let mut j = gi + 1;
            while j < views.len() && group_kinds[j] == gk && views[j].kind == views[gi].kind {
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
        match kind {
            "texts" => {
                let mut p = gi;
                while p < gj {
                    let e = (p + TEXT_CHUNK).min(gj);
                    let m = e - p;
                    groups.push(ItemGroupView {
                        kind: "texts".into(),
                        height: m as f32 * 52.0,
                        cols: 1,
                        card_width: 108.0,
                        items: ModelRc::new(VecModel::from(views[p..e].to_vec())),
                        gap_top: 0.0,
                        gap_bottom: if e == gj { 8.0 } else { 0.0 },
                        round_top: p == gi && !(gi == 0 && first_run_continues),
                        round_bottom: e == gj,
                        offset_y: 0.0,
                    });
                    p = e;
                }
            }
            "images" => {
                let (cols, card_w) = image_grid_layout(n);
                let ch = card_w + 30.0;
                let mut p = gi;
                while p < gj {
                    let e = (p + cols * IMAGE_CHUNK_ROWS).min(gj);
                    let m = e - p;
                    let rows = (m + cols - 1) / cols;
                    let height = rows as f32 * ch + rows.saturating_sub(1) as f32 * 8.0;
                    let mut group_items = views[p..e].to_vec();
                    for it in &mut group_items {
                        it.card_width = card_w;
                    }
                    groups.push(ItemGroupView {
                        kind: "images".into(),
                        height,
                        cols: cols as i32,
                        card_width: card_w,
                        items: ModelRc::new(VecModel::from(group_items)),
                        gap_top: 0.0,
                        gap_bottom: 8.0,
                        round_top: true,
                        round_bottom: true,
                        offset_y: 0.0,
                    });
                    p = e;
                }
            }
            _ => {
                groups.push(ItemGroupView {
                    kind: "single".into(),
                    height: views[gi].row_height,
                    cols: 1,
                    card_width: 108.0,
                    items: ModelRc::new(VecModel::from(views[gi..gj].to_vec())),
                    gap_top: 0.0,
                    gap_bottom: 8.0,
                    round_top: true,
                    round_bottom: true,
                    offset_y: 0.0,
                });
            }
        }
        gi = gj;
    }
    groups
}

/// 从 `start_y` 起给一段 groups 写 offset_y 并计算 item_geom；累加顺序必须与全量
/// 路径一致（前缀末尾用同一表达式续上），才能保证 f32 坐标逐位一致。
fn assign_group_geometry(
    groups: &mut [ItemGroupView],
    start_y: f32,
) -> (HashMap<i64, (f32, f32)>, f32) {
    let mut geom: HashMap<i64, (f32, f32)> = HashMap::new();
    let mut gy: f32 = start_y;
    for g in groups {
        g.offset_y = gy;
        gy += g.gap_top;
        let n = g.items.row_count();
        match g.kind.as_str() {
            "texts" => {
                for k in 0..n {
                    if let Some(it) = g.items.row_data(k) {
                        geom.insert(it.id as i64, (gy + k as f32 * 52.0, 52.0));
                    }
                }
            }
            "images" => {
                let cols = (g.cols.max(1)) as usize;
                let ch = g.card_width + 30.0;
                for k in 0..n {
                    if let Some(it) = g.items.row_data(k) {
                        geom.insert(it.id as i64, (gy + (k / cols) as f32 * (ch + 8.0), ch));
                    }
                }
            }
            _ => {
                if let Some(it) = g.items.row_data(0) {
                    geom.insert(it.id as i64, (gy, g.height));
                }
            }
        }
        gy += g.height + g.gap_bottom;
    }
    (geom, gy)
}

/// 全量布局：reload / 删除 / 筛选等成员大变的路径仍走这里。
fn layout_all_groups(
    views: &[ItemView],
    group_kinds: &[&'static str],
) -> (Vec<ItemGroupView>, HashMap<i64, (f32, f32)>, f32) {
    let mut groups = build_groups(views, group_kinds, false);
    if let Some(first) = groups.first_mut() {
        first.gap_top = 8.0;
    }
    let (geom, height) = assign_group_geometry(&mut groups, 0.0);
    (groups, geom, height)
}

/// 增量布局：保留前缀 groups 原样，把它之后的 groups 换成重建的后缀并只重算
/// 后缀的 offset/几何。返回 (cut, 后缀 item_geom, 新的内容总高度)；`from` 不在
/// group 边界时返回 None，调用方必须回退全量重建。
fn append_group_layout(
    groups: &mut Vec<ItemGroupView>,
    suffix_views: &[ItemView],
    suffix_kinds: &[&'static str],
    from: usize,
    continues_text_run: bool,
) -> Option<(usize, HashMap<i64, (f32, f32)>, f32)> {
    let cut = group_cut_at_item(groups, from)?;
    let start_y = if cut == 0 {
        0.0
    } else {
        let prev = &groups[cut - 1];
        prev.offset_y + prev.gap_top + (prev.height + prev.gap_bottom)
    };
    let mut suffix = build_groups(suffix_views, suffix_kinds, continues_text_run);
    if from == 0 {
        if let Some(first) = suffix.first_mut() {
            first.gap_top = 8.0;
        }
    }
    let (geom, content_height) = assign_group_geometry(&mut suffix, start_y);
    groups.truncate(cut);
    groups.extend(suffix);
    Some((cut, geom, content_height))
}

#[derive(Default)]
struct VirtualWindow {
    groups: Vec<ItemGroupView>,
    start: usize,
    end: usize,
}

/// 只描述渲染结果里会随选择/收藏变化的字段，不含任何列表结构信息。
/// multi 每次纯 UI 变化都从 State 重取；favorite 记录尚未被列表数据确认的
/// 乐观收藏翻转，任何整表/分页写回都要先按它校正一遍，直到某次查询结果里的值
/// 与它一致（说明写库后的新值已经回到列表）才移除。
#[derive(Default)]
struct UiFlags {
    multi: HashSet<i64>,
    favorite: HashMap<i64, bool>,
}

impl UiFlags {
    fn sync_multi(&mut self, multi: &[i64]) {
        self.multi.clear();
        self.multi.extend(multi.iter().copied());
    }
}

/// 全表替换（reload / 分页追加）后重新应用仍待确认的收藏覆盖。
///
/// toggle_favorite 是乐观更新：先写库、再改内存与覆盖表。但此时可能有一份更早
/// 发出、读到旧 favorite 的列表查询正在飞；它回来时 gen / filter / keyword 仍然
/// 匹配，会把 s.items 整体换回旧快照。这里把覆盖重新盖回去，星标就不会被旧快照
/// 回退。覆盖的移除条件只有两个：条目已不在结果里（落点消失），或结果里的值已经
/// 与覆盖一致（写库后的新值已经回到列表，不再需要覆盖）。
///
/// 返回本次真正改写的条目数（0 表示没有旧快照需要修正）。
fn reapply_favorite_overrides(items: &mut [ClipItem], overrides: &mut HashMap<i64, bool>) -> usize {
    if overrides.is_empty() {
        return 0;
    }
    let mut applied = 0usize;
    overrides.retain(|id, want| match items.iter_mut().find(|it| it.id == *id) {
        Some(it) => {
            if it.favorite == *want {
                false // 列表已反映写库结果，覆盖完成使命
            } else {
                it.favorite = *want;
                applied += 1;
                true // 仍是旧快照，继续保留覆盖
            }
        }
        None => false,
    });
    applied
}

/// 当前虚拟窗口（Slint 正在显示/预取的窗口）里的条目 id → 是否已按“有缩略图”布局。
fn visible_window_thumbs() -> HashMap<i64, bool> {
    VIRTUAL_LIST.with(|cell| {
        let v = cell.borrow();
        let start = v.start.min(v.groups.len());
        let end = v.end.min(v.groups.len());
        let mut ids = HashMap::new();
        for g in &v.groups[start..end] {
            for k in 0..g.items.row_count() {
                if let Some(it) = g.items.row_data(k) {
                    ids.insert(it.id as i64, it.image_thumb);
                }
            }
        }
        ids
    })
}

/// 当前可见窗口里的全部 id：它们是缓存淘汰的保护集，保证已画出的缩略图不会消失。
fn visible_window_ids() -> HashSet<i64> {
    visible_window_thumbs().into_keys().collect()
}

/// preview 是否是单行、且文件名看起来是图片。纯内存判断，UI 线程先做它做粗筛，
/// 避免为不可能有缩略图的 file 行排队（它的真实路径要读库解密，代价高）。
fn preview_is_image_file(preview: &str) -> bool {
    let mut lines = preview.lines();
    let Some(name) = lines.next() else {
        return false;
    };
    lines.next().is_none() && is_image_file_name(name)
}

/// 从一条已打开的记录里解出 file 条目的图片路径。
///
/// 会持 Repo 锁做 SQLite 读 + AES 解密，因此调用方不得同时持有 State 锁；
/// worker 用它做淘汰后的补图解析，UI 线程只允许在已经释放 State 锁的渲染路径里用。
fn file_image_path_from_repo(repo: &Repo, id: i64) -> Option<String> {
    let content = repo.get_content(id).map(|x| x.1).ok()?;
    let text = String::from_utf8(content).ok()?;
    let path = text.lines().next()?.trim();
    if path.is_empty() {
        None
    } else {
        Some(path.to_string())
    }
}

/// 单图片文件：读取解密后的文件路径并生成缩略图（每轮最多 4 个，避免首屏解密放大）。
/// `candidates` 按列表顺序给出 (id, preview)。解析路径时要短暂持 Repo 锁，调用方
/// 不得持有 State 锁。像素直接进入 UI 线程唯一的 THUMB_CACHE，State 不再保存 raw。
fn preload_file_thumbs<'a>(
    repo: &Arc<Mutex<Repo>>,
    candidates: impl IntoIterator<Item = (i64, &'a str)>,
) -> Vec<i64> {
    if !thumbs_enabled() {
        return Vec::new();
    }
    let mut file_budget = 4usize;
    let protected = visible_window_ids();
    let mut decoded = Vec::new();
    for (id, preview) in candidates {
        if file_budget == 0 {
            break;
        }
        if thumb_cached(id) || !preview_is_image_file(preview) {
            continue;
        }
        let path = {
            let repo = repo.lock().unwrap();
            file_image_path_from_repo(&repo, id)
        };
        let Some(path) = path else { continue };
        if let Some((w, h, raw)) = load_thumb_pixels(&path, false) {
            let image = image_from_rgba(w, h, &raw);
            THUMB_CACHE.with(|cache| {
                cache
                    .borrow_mut()
                    .insert(id, image, thumb_image_bytes(w, h), &protected);
            });
            decoded.push(id);
            file_budget -= 1;
        }
    }
    decoded
}

/// 增量追加只为本轮会重建的 suffix 挑预解码候选：file 行且未缓存、未失败。
/// 前缀视图的 image_thumb 已固化在旧 group 里；若也替前缀预解码，缓存会先
/// 出现条目而旧占位仍是 false，随后的一致性校验就会迫使整表回退。前缀的
/// 占位保持原样，由后续全量重建按缓存重新判定。
fn incremental_thumb_candidates<'a>(
    suffix: &'a [ClipItem],
    cached: impl Fn(i64) -> bool,
    failed: &HashSet<i64>,
) -> Vec<(i64, &'a str)> {
    suffix
        .iter()
        .filter(|it| it.kind == "file" && !cached(it.id) && !failed.contains(&it.id))
        .map(|it| (it.id, it.preview.as_str()))
        .collect()
}

/// 只为当前虚拟窗口里仍缺缩略图的条目排解码任务。
/// 是否命中只看 UI 线程唯一的 THUMB_CACHE：淘汰后就是普通 miss，会在这里重新调度；
/// thumb_failed（真实解码失败）与 thumb_pending（在飞）仍会阻止重复排队。
fn schedule_visible_thumbs(st: &Arc<Mutex<State>>) {
    let visible = visible_window_thumbs();
    if visible.is_empty() {
        return;
    }
    let ready: HashSet<i64> = THUMB_CACHE.with(|cache| {
        let cache = cache.borrow();
        visible
            .keys()
            .copied()
            .filter(|id| cache.contains(*id))
            .collect()
    });
    // 只收集任务，不做任何图片路径解析：file 行的路径要走 SQLite 读 + AES 解密，
    // 放在这里会持着 State 锁抢 Repo 锁、卡住 UI。路径留给 worker 解析。
    let mut s = st.lock().unwrap();
    let mut jobs = Vec::new();
    for it in &s.items {
        let id = it.id;
        let Some(&expects_thumb) = visible.get(&id) else {
            continue;
        };
        if !expects_thumb
            || ready.contains(&id)
            || s.thumb_failed.contains(&id)
            || s.thumb_pending.contains(&id)
        {
            continue;
        }
        let (source, persist) = match it.kind.as_str() {
            "image" => {
                let persist =
                    std::path::Path::new(&it.image_path).parent() == Some(s.paths.images.as_path());
                (ThumbSource::Path(it.image_path.clone()), persist)
            }
            // 图片文件只有在本轮 render 已按“大缩略图”布局（image_thumb=true）时才
            // 能在淘汰后回填；否则 86px 的紧凑行里塞缩略图会破坏既有几何。
            // preview 的文件名判断是纯内存的，可以在这里先做；真实路径交给 worker。
            "file" => {
                if !preview_is_image_file(&it.preview) {
                    continue;
                }
                (ThumbSource::ClipId(id), false)
            }
            _ => continue,
        };
        jobs.push(ThumbJob {
            id,
            source,
            persist,
        });
    }
    for job in jobs {
        s.thumb_pending.insert(job.id);
        if let Some(tx) = &s.thumb_tx {
            let _ = tx.send(job);
        }
    }
}

/// 可见窗口 hydration：每次从唯一缓存取 Image（共享像素缓冲）并 touch（MRU）。
/// 完整列表侧模型没有 Image，因此淘汰后的旧引用不会残留。文件行若 render 时
/// 没预留缩略图空间（image_thumb=false），这里不能偷偷把它改成大图。
fn hydrate_window_thumbs(window: &mut [ItemGroupView]) {
    THUMB_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.entries.is_empty() {
            return;
        }
        for g in window.iter_mut() {
            let n = g.items.row_count();
            let mut vals = Vec::with_capacity(n);
            let mut changed = false;
            for k in 0..n {
                if let Some(mut it) = g.items.row_data(k) {
                    let wants_thumb = it.is_image || it.image_thumb;
                    let img = if wants_thumb {
                        cache.get(it.id as i64)
                    } else {
                        None
                    };
                    if let Some(img) = img {
                        it.thumb = img.clone();
                        it.image_thumb = true;
                        changed = true;
                    } else if it.thumb.size().width != 0 || it.thumb.size().height != 0 {
                        // 强制刷新同一个已经 hydration 过的窗口时，cache miss 必须清掉
                        // 旧 Image 引用，不能继续显示已被淘汰的缩略图。
                        it.thumb = Image::default();
                        changed = true;
                    }
                    vals.push(it);
                }
            }
            if changed {
                g.items = ModelRc::new(VecModel::from(vals));
            }
        }
    });
}

/// 把窗口内 ItemView 的纯 UI 字段（multi-selected / favorite）校正成当前快照。
/// 只在字段确有差异时替换该 group 的 items 模型，结构字段与 thumb 原样保留
/// （thumb 随后由 hydrate_window_thumbs 从缓存补回）。返回是否真的改写过字段。
fn reconcile_window_flags(window: &mut [ItemGroupView]) -> bool {
    let mut any_changed = false;
    UI_FLAGS.with(|cell| {
        let flags = cell.borrow();
        for g in window.iter_mut() {
            let n = g.items.row_count();
            if n == 0 {
                continue;
            }
            let mut vals: Vec<ItemView> = Vec::with_capacity(n);
            let mut changed = false;
            for k in 0..n {
                let Some(mut it) = g.items.row_data(k) else {
                    continue;
                };
                let id = it.id as i64;
                let multi = flags.multi.contains(&id);
                if it.multi_selected != multi {
                    it.multi_selected = multi;
                    changed = true;
                }
                if let Some(fav) = flags.favorite.get(&id) {
                    if it.favorite != *fav {
                        it.favorite = *fav;
                        changed = true;
                    }
                }
                vals.push(it);
            }
            if changed {
                g.items = ModelRc::new(VecModel::from(vals));
                any_changed = true;
            }
        }
    });
    any_changed
}

/// 纯 UI 状态变化（选中集合 / 收藏星标）后的窗口局部刷新。
/// 只把当前虚拟窗口的 ItemView 字段校正后重发这一个窗口：不重建 groups、不克隆
/// 全部 items、不重算内容高度与 item_geom；数据/顺序/分组变化仍走 render_items。
fn refresh_window_flags(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (selected_id, selected_count) = {
        let s = st.lock().unwrap();
        let count = if !s.multi.is_empty() {
            s.multi.len() as i32
        } else if s.selected_id > 0 {
            1
        } else {
            0
        };
        UI_FLAGS.with(|cell| cell.borrow_mut().sync_multi(&s.multi));
        (s.selected_id, count)
    };
    let scroll_y = ui.get_main_scroll_y();
    ui.set_selected_id(selected_id.min(i32::MAX as i64) as i32);
    ui.set_selected_count(selected_count);
    // 先把当前窗口内的 groups 就地校正（保持 side-model 与选择一致）。只有
    // multi/favorite 字段真的变了才重发窗口模型：字段没变时 Slint 依据根
    // selected-id/selected-count 就能更新高亮，重发只会让入场动画重放。
    let changed = VIRTUAL_LIST.with(|cell| {
        let mut vw = cell.borrow_mut();
        let start = vw.start.min(vw.groups.len());
        let end = vw.end.min(vw.groups.len());
        if start < end {
            reconcile_window_flags(&mut vw.groups[start..end])
        } else {
            false
        }
    });
    if !changed {
        return;
    }
    let _ = apply_virtual_window(ui, true);
    // 重发窗口模型后保证视口位置不漂移；但内容高度变短时 apply 已把越界滚动
    // 夹紧并回写，这里只能恢复仍在合法范围内的旧位置（不能把越界旧值写回去）。
    let vh = effective_main_viewport_height(ui.get_main_viewport_height());
    let (restore_y, _) = clamp_main_scroll_y(-scroll_y, ui.get_main_content_height(), vh);
    if ui.get_main_scroll_y() != -restore_y {
        ui.set_main_scroll_y(-restore_y);
    }
}

/// 以当前可见窗口为保护集，把缩略图缓存压回字节预算。
fn trim_thumb_cache_to_visible() {
    let protected = visible_window_ids();
    let over = THUMB_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.trim(&protected);
        cache.total_bytes > cache.budget_bytes
    });
    if over && !THUMB_BUDGET_WARNED.swap(true, Ordering::AcqRel) {
        crate::logging::info(&format!(
            "thumb cache over budget {} bytes: visible window itself exceeds budget; keeping visible thumbnails",
            THUMB_BUDGET_BYTES
        ));
    }
}

/// 缩略图缓存更新：只刷新当前可见窗口的 ItemView.thumb，不重建全表视图模型。
fn refresh_visible_thumb_views(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let _ = apply_virtual_window(ui, true);
    schedule_visible_thumbs(st);
}

/// 主列表视口高度：首次布局前 Slint 可能还报告 0，沿用既有的 600px 估计。
fn effective_main_viewport_height(vh: f32) -> f32 {
    if vh > 0.0 {
        vh
    } else {
        600.0
    }
}

/// 把内容坐标的滚动偏移夹回 `[0, (content_height - viewport_height).max(0)]`。
/// 返回 (夹后的 y, 是否越界需要回写 main-scroll-y)。内容变短后旧的深滚动值
/// 不再合法，必须先夹紧再选虚拟窗口，否则 partition_point 会得到空窗口。
fn clamp_main_scroll_y(raw_y: f32, content_height: f32, viewport_height: f32) -> (f32, bool) {
    let max_y = (content_height - viewport_height).max(0.0);
    let y = if raw_y.is_nan() || max_y.is_nan() {
        0.0
    } else {
        raw_y.clamp(0.0, max_y)
    };
    (y, y != raw_y)
}

/// 按内容坐标视口 `[y, y + viewport_height]` 与上下 buffer 选出要送进 Slint 的
/// group 半开区间 [start, end)。调用方必须先把 y clamp 到合法范围。
fn window_group_range(
    groups: &[ItemGroupView],
    y: f32,
    viewport_height: f32,
    buffer: f32,
) -> (usize, usize) {
    let top = y - buffer;
    let bottom = y + viewport_height + buffer;
    let total = groups.len();
    let start = groups.partition_point(|g| g.offset_y + g.gap_top + g.height + g.gap_bottom < top);
    let mut end = start;
    while end < total {
        if groups[end].offset_y > bottom {
            break;
        }
        end += 1;
    }
    (start, end)
}

/// 清掉全量 side-model 里首屏入场动画字段，返回是否有改动。只应在初始窗口
/// 已送进 Slint 后调用：清除源模型不会影响已经发出的窗口快照，但后续任何
/// `set_groups`（滚动、局部刷新、分页重建）克隆到的都是 enter_anim=false。
fn clear_enter_anim(groups: &mut [ItemGroupView]) -> bool {
    let mut cleared = false;
    for g in groups.iter_mut() {
        let n = g.items.row_count();
        let mut vals: Vec<ItemView> = Vec::with_capacity(n);
        let mut changed = false;
        for k in 0..n {
            let Some(mut it) = g.items.row_data(k) else {
                continue;
            };
            if it.enter_anim || it.enter_delay != 0 {
                it.enter_anim = false;
                it.enter_delay = 0;
                changed = true;
            }
            vals.push(it);
        }
        if changed {
            g.items = ModelRc::new(VecModel::from(vals));
            cleared = true;
        }
    }
    cleared
}

/// 手动窗口化虚拟滚动：全量 groups 只保存在 UI 线程；
/// 每次滚动只在窗口越过 group 边界时替换 Slint 的模型（通常 10 个左右可见块）。
fn apply_virtual_window(ui: &AppWindow, force: bool) -> bool {
    // 下面的回写会让 Slint 同步派发 viewport_scrolled 回调，回调再次进入这里。
    // 重入的这次立即返回，外层在回写后按 clamp 后的 y 完成本次窗口更新。
    if SCROLL_WRITEBACK.with(|flag| flag.get()) {
        return false;
    }
    let vh = effective_main_viewport_height(ui.get_main_viewport_height());
    let raw_y = (-ui.get_main_scroll_y()).max(0.0);
    let (y, out_of_range) = clamp_main_scroll_y(raw_y, ui.get_main_content_height(), vh);
    if out_of_range {
        // 必须在借用 VIRTUAL_LIST 之前回写：回写触发的重入回调会再调本函数。
        SCROLL_WRITEBACK.with(|flag| {
            flag.set(true);
            let _guard = ThreadFlagGuard(flag);
            ui.set_main_scroll_y(-y);
        });
    }
    const BUFFER: f32 = 64.0;
    let mut send: Option<Vec<ItemGroupView>> = None;
    VIRTUAL_LIST.with(|cell| {
        let mut vw = cell.borrow_mut();
        let (start, end) = window_group_range(&vw.groups, y, vh, BUFFER);
        debug_assert!(start <= end && end <= vw.groups.len());
        if !force && vw.start == start && vw.end == end {
            return;
        }
        vw.start = start;
        vw.end = end;
        send = Some(vw.groups[start..end].to_vec());
    });
    if let Some(mut window) = send {
        reconcile_window_flags(&mut window);
        hydrate_window_thumbs(&mut window);
        ui.set_groups(ModelRc::new(VecModel::from(window)));
        trim_thumb_cache_to_visible();
        true
    } else {
        false
    }
}

fn thumbs_enabled() -> bool {
    std::env::var("ARPEGGIO_NO_THUMBS")
        .map(|v| v.is_empty())
        .unwrap_or(true)
}

fn render_items(ui: &AppWindow, st: &Arc<Mutex<State>>) -> f32 {
    // 第一阶段：把构建视图需要的数据整体取走后立刻释放 State 锁。之后解析 file
    // 图片路径要持 Repo 锁做 SQLite 读 + AES 解密，绝不能和 State 锁叠在一起 ——
    // 两者同时持有会让首帧/滚动抢锁，UI 线程被后台查询阻塞。
    let (lang, enter_anim, items_for_views, multi, total, selected, repo, thumb_failed) = {
        let mut s = st.lock().unwrap();
        let lang = s.settings.language.clone();
        let enter_anim = s.enter_anim;
        s.enter_anim = false;
        (
            lang,
            enter_anim,
            s.items.clone(),
            s.multi.clone(),
            s.total,
            s.selected_id,
            s.repo.clone(),
            s.thumb_failed.clone(),
        )
    };
    let group_kinds = compute_group_kinds(&items_for_views);
    // 单图片文件：先同步解码少量（每轮最多 4 个）缩略图，像素进 THUMB_CACHE。
    let decoded = preload_file_thumbs(
        &repo,
        items_for_views
            .iter()
            .filter(|it| {
                it.kind == "file" && !thumb_cached(it.id) && !thumb_failed.contains(&it.id)
            })
            .map(|it| (it.id, it.preview.as_str())),
    );
    if !decoded.is_empty() {
        // 之前解码失败过的同一 id 现在有真实缩略图了，别让旧 failed 状态
        // 在它之后被淘汰时阻止重新调度。
        let mut s = st.lock().unwrap();
        for id in decoded {
            s.thumb_failed.remove(&id);
        }
    }
    // 完整列表的 ItemView 只保存缩略图是否存在（布局用），thumb 一律为空 Image；
    // 可见窗口稍后由 apply_virtual_window → hydrate_window_thumbs 从唯一缓存填充。
    let mut views = Vec::with_capacity(items_for_views.len());
    for (idx, it) in items_for_views.iter().enumerate() {
        let has_thumb = it.kind == "image" || (it.kind == "file" && thumb_cached(it.id));
        let ms = multi.contains(&it.id);
        views.push(make_view(
            it,
            has_thumb,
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
    // 旧版 displaySelectedCount：多选时显示 multi 数量，否则有 active 选中项时视为 1 条。
    let selected_count = if !multi.is_empty() {
        multi.len() as i32
    } else if selected > 0 {
        1
    } else {
        0
    };
    // 首页分组：连续同 kind 的文本/代码、图片合并；但相邻项目过多时会拆成
    // 有界的 ListView 行（texts 每块最多 8 行、images 每块最多 2 个网格行）。
    // 否则“图片/文本”筛选就是单个巨型 group，ListView 只虚拟化 group、等于失效。
    // 分组/切块/几何与增量 append 共用 build_groups / assign_group_geometry。
    let (groups, geom, gy) = layout_all_groups(&views, &group_kinds);
    // groups 已按 State 全量重建：多选快照重置为真实值。收藏覆盖不能清空 ——
    // 它可能正挡住一份“先于写库发出、晚于写库返回”的旧查询快照；只丢弃已不在
    // 当前列表里的条目（落点消失，覆盖没有意义）。
    UI_FLAGS.with(|cell| {
        let mut f = cell.borrow_mut();
        f.sync_multi(&multi);
        f.favorite
            .retain(|id, _| items_for_views.iter().any(|it| it.id == *id));
    });
    st.lock().unwrap().item_geom = geom;
    // Slint 只读 root.items.length，用只报告行数的模型，避免复制全量 ItemView。
    ui.set_items(item_count_model(views.len()));
    ui.set_total(total.min(i32::MAX as i64) as i32);
    ui.set_selected_id(selected.min(i32::MAX as i64) as i32);
    ui.set_selected_count(selected_count);
    ui.set_main_content_height(gy);
    // 整个内容坐标只存在 Rust/side-model 中；Slint 只拿可见窗口的 group。
    VIRTUAL_LIST.with(|cell| {
        let mut s = cell.borrow_mut();
        s.groups = groups;
        s.start = 0;
        s.end = 0;
    });
    let _ = apply_virtual_window(ui, true);
    if enter_anim {
        // 首屏窗口已经由 apply_virtual_window 克隆并送进 Slint（带 enter_anim），
        // 淡入照常播放。side-model 是以后所有窗口重发/滚回的克隆源，这里立刻
        // 清零，保证此后 set_groups 不会再次触发首屏入场动画。
        VIRTUAL_LIST.with(|cell| {
            clear_enter_anim(&mut cell.borrow_mut().groups);
        });
    }
    schedule_visible_thumbs(st);
    ui.set_loading(false);
    LAYOUT_LANG.with(|cell| *cell.borrow_mut() = Some(lang));
    gy
}

/// 分页追加的增量渲染：只重建最后一个受影响的 kind-run/尾段，前缀 groups 与
/// item_geom 原样沿用；不改 reload_gen，也不改动正在飞查询的校验状态。
/// 返回 Some(新内容高度) 表示成功；None 表示当前状态不适合增量（布局签名变化、
/// 前缀边界/缩略图占位对不上等），调用方必须回退 render_items。
fn append_items_incremental(ui: &AppWindow, st: &Arc<Mutex<State>>, old_len: usize) -> Option<f32> {
    let (lang, multi, multi_set, total, selected, repo, plan, suffix_items, file_candidates) = {
        let s = st.lock().unwrap();
        // 首帧入场动画的 stagger 只按整表渲染建立；分页时若尚未消费就回退全量。
        if s.enter_anim || old_len == 0 || old_len >= s.items.len() {
            return None;
        }
        let plan = plan_incremental_append(&s.items[..old_len], &s.items[old_len..])?;
        let lang = s.settings.language.clone();
        if LAYOUT_LANG.with(|cell| cell.borrow().as_deref() != Some(lang.as_str())) {
            return None;
        }
        let multi = s.multi.clone();
        let multi_set: HashSet<i64> = multi.iter().copied().collect();
        let suffix_items = s.items[plan.from..].to_vec();
        // 只为本轮要重建的 suffix 预解码 file 缩略图；前缀不参与，避免它已固化的
        // image_thumb 占位被本轮 preload 改写而触发下面的前缀一致性校验回退全量。
        let file_candidates: Vec<(i64, String)> =
            incremental_thumb_candidates(&suffix_items, thumb_cached, &s.thumb_failed)
                .into_iter()
                .map(|(id, preview)| (id, preview.to_string()))
                .collect();
        (
            lang,
            multi,
            multi_set,
            s.total,
            s.selected_id,
            s.repo.clone(),
            plan,
            suffix_items,
            file_candidates,
        )
    };

    // 与 render_items 一样，在构建新视图前先同步解码少量 file 缩略图；候选只来自
    // 本轮会重建的 suffix（见 incremental_thumb_candidates），不会改动前缀的占位。
    let decoded = preload_file_thumbs(
        &repo,
        file_candidates
            .iter()
            .map(|(id, preview)| (*id, preview.as_str())),
    );
    if !decoded.is_empty() {
        let mut s = st.lock().unwrap();
        for id in decoded {
            s.thumb_failed.remove(&id);
        }
    }

    let validated_cut = VIRTUAL_LIST.with(|cell| -> Option<usize> {
        let vw = cell.borrow();
        if vw.groups.iter().map(|g| g.items.row_count()).sum::<usize>() != old_len {
            return None;
        }
        let cut = group_cut_at_item(&vw.groups, plan.from)?;
        // 增量只允许从既有 group 边界开始重建；前缀的 file 缩略图占位也要仍与
        // 缓存一致（否则全量重建会改变前缀几何）。不满足就让调用方走全量。
        if prefix_layout_drift(&vw.groups, cut, thumb_cached) {
            return None;
        }
        Some(cut)
    })?;

    let suffix_kinds = compute_group_kinds(&suffix_items);
    let mut views = Vec::with_capacity(suffix_items.len());
    for (idx, it) in suffix_items.iter().enumerate() {
        let has_thumb = it.kind == "image" || (it.kind == "file" && thumb_cached(it.id));
        let ms = multi_set.contains(&it.id);
        views.push(make_view(
            it,
            has_thumb,
            ms,
            suffix_kinds[idx],
            &lang,
            false,
            0,
        ));
    }

    let mut applied: Option<(usize, HashMap<i64, (f32, f32)>, f32, bool)> = None;
    VIRTUAL_LIST.with(|cell| {
        let mut vw = cell.borrow_mut();
        let window_end = vw.end;
        applied = append_group_layout(
            &mut vw.groups,
            &views,
            &suffix_kinds,
            plan.from,
            plan.continues_text_run,
        )
        .map(|(cut, geom, height)| (cut, geom, height, window_needs_resend(window_end, cut)));
    });
    let (cut, suffix_geom, content_height, window_touches_suffix) = applied?;
    debug_assert_eq!(cut, validated_cut);

    UI_FLAGS.with(|cell| cell.borrow_mut().sync_multi(&multi));
    {
        let mut s = st.lock().unwrap();
        s.item_geom.extend(suffix_geom);
    }
    let selected_count = if !multi.is_empty() {
        multi.len() as i32
    } else if selected > 0 {
        1
    } else {
        0
    };
    ui.set_items(item_count_model(plan.from + suffix_items.len()));
    ui.set_total(total.min(i32::MAX as i64) as i32);
    ui.set_selected_id(selected.min(i32::MAX as i64) as i32);
    ui.set_selected_count(selected_count);
    ui.set_main_content_height(content_height);
    // 只有旧窗口真的覆盖到被替换的尾段才强制重发；否则窗口模型仍是有效前缀，
    // apply_virtual_window 会按当前滚动位置在窗口变化时自行更新。
    let _ = apply_virtual_window(ui, window_touches_suffix);
    schedule_visible_thumbs(st);
    ui.set_loading(false);
    Some(content_height)
}

/// 后台列表查询的请求标识。`gen` 由每次重载请求递增；只有 generation、filter、
/// keyword 都仍与当前 State 一致时，后台结果才允许写回（reload 与 load_more 共用）。
#[derive(Clone, Debug, PartialEq, Eq)]
struct ListQueryKey {
    gen: u64,
    filter: usize,
    keyword: String,
}

impl ListQueryKey {
    fn is_current(&self, gen: u64, filter: usize, keyword: &str) -> bool {
        self.gen == gen && self.filter == filter && self.keyword == keyword
    }
}

impl State {
    fn list_query_key(&self) -> ListQueryKey {
        ListQueryKey {
            gen: self.reload_gen,
            filter: self.filter,
            keyword: self.keyword.clone(),
        }
    }

    /// 推进 generation：所有在飞的后台结果都会因此失效。
    fn bump_reload_gen(&mut self) -> ListQueryKey {
        self.reload_gen = self.reload_gen.wrapping_add(1);
        self.list_query_key()
    }
}

/// 重载列表：SQLite 查询放到后台线程，UI 线程只负责收集参数和把结果写回。
/// 同一时刻最多一个在飞查询；期间到来的新请求只记录 reload_pending，由完成回调
/// 按最新参数合并成一次查询，因此快速连续输入不会堆积并发查询。
fn reload(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (key, repo) = {
        let mut s = st.lock().unwrap();
        let key = s.bump_reload_gen();
        if s.reload_in_flight {
            s.reload_pending = true;
            return;
        }
        s.reload_in_flight = true;
        (key, s.repo.clone())
    };
    spawn_reload_query(ui.as_weak(), st.clone(), key, repo);
}

fn spawn_reload_query(
    weak: Weak<AppWindow>,
    st: Arc<Mutex<State>>,
    key: ListQueryKey,
    repo: Arc<Mutex<Repo>>,
) {
    let (kind, favorite) = filter_kind(key.filter);
    std::thread::spawn(move || {
        // 后台只持有 repo 和查询参数，不持有 Arc<Mutex<State>>。
        let result = {
            let repo = repo.lock().unwrap();
            repo.list(&ListQuery {
                keyword: key.keyword.clone(),
                kind,
                favorite,
                limit: 20,
                offset: 0,
            })
        };
        let st_for_error = st.clone();
        if slint::invoke_from_event_loop(move || {
            let Some(ui) = weak.upgrade() else {
                st.lock().unwrap().reload_in_flight = false;
                return;
            };
            finish_reload(&ui, &st, key, result);
        })
        .is_err()
        {
            // 事件循环已退出：回调永远不会执行，必须在这里释放闸门与 pending，
            // 否则 reload_in_flight 会永远停在 true。
            let mut s = st_for_error.lock().unwrap();
            s.reload_in_flight = false;
            s.reload_pending = false;
        }
    });
}

/// 后台 reload 结果回到 UI 线程：generation / filter / keyword 仍匹配才写回；过期结果
/// 直接丢弃，必要时按最新参数补发唯一一次查询（合并掉在飞期间的所有请求）。
fn finish_reload(
    ui: &AppWindow,
    st: &Arc<Mutex<State>>,
    key: ListQueryKey,
    result: anyhow::Result<ListResult>,
) {
    let mut apply = false;
    let mut next: Option<ListQueryKey> = None;
    {
        let mut s = st.lock().unwrap();
        if key.is_current(s.reload_gen, s.filter, &s.keyword) {
            // 有待处理请求时 generation 必然已变，因此这里 pending 清零只是防御性收尾。
            s.reload_pending = false;
            // 先释放“在飞”标记：apply 里的自动补页需要能立刻发起分页请求。
            s.reload_in_flight = false;
            apply = true;
        } else if std::mem::take(&mut s.reload_pending) {
            next = Some(s.list_query_key());
        }
    }
    if apply {
        match result {
            Ok(res) => apply_reload_result(ui, st, &key, res),
            Err(e) => eprintln!("list failed: {e}"),
        }
    }
    if let Some(key) = next {
        let repo = st.lock().unwrap().repo.clone();
        // 保持 reload_in_flight = true，直到这一轮补发的查询回来。
        spawn_reload_query(ui.as_weak(), st.clone(), key, repo);
    } else if !apply {
        st.lock().unwrap().reload_in_flight = false;
        // 同步重载（启动 / 开发钩子）推进 generation 后，被丢弃的旧结果会走到这里。
        // 若当前列表还没撑满一屏（没有滚动条就不会再触发 near-end），补一次分页。
        let main_page = st.lock().unwrap().page == PAGE_MAIN;
        let vh = ui.get_main_viewport_height();
        if main_page && vh > 0.0 && ui.get_main_content_height() <= vh {
            load_more(ui, st);
        }
    }
}

/// 把一次仍然有效的查询结果写回列表并重绘（UI 线程）。
fn apply_reload_result(
    ui: &AppWindow,
    st: &Arc<Mutex<State>>,
    key: &ListQueryKey,
    res: ListResult,
) {
    let mut s = st.lock().unwrap();
    if !key.is_current(s.reload_gen, s.filter, &s.keyword) {
        return; // 同步重载（启动 / 开发钩子）已推进 generation
    }
    let prev_idx = s.items.iter().position(|it| it.id == s.selected_id);
    let had_selection = s.selected_id > 0;
    s.items = res.items;
    // 这份结果可能是“先于写库发出、读到旧 favorite”的旧快照：把尚未被确认的
    // 乐观收藏覆盖重新盖回去，否则 render_items 之后星标就会被旧值回退。
    UI_FLAGS.with(|cell| reapply_favorite_overrides(&mut s.items, &mut cell.borrow_mut().favorite));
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
    let content_h = render_items(ui, st);
    // 图片等首屏 20 条可能不足一屏，ListView 没有滚动条就永远触发不了 near-end；
    // 用本次 render 计算出的精确内容高度判断，未撑满时自动再补页。
    let more = {
        let s = st.lock().unwrap();
        (s.items.len() as i64) < s.total && s.page == PAGE_MAIN
    };
    let vh = ui.get_main_viewport_height();
    if more && vh > 0.0 && content_h <= vh {
        load_more(ui, st);
    }
}

/// 同步重载：只给启动 / 开发钩子用（detail-image、menu、ARPEGGIO_START_FILTER 需要
/// reload 返回时 s.items 已就绪）。运行期一律走 reload() 的异步路径。
/// 它会推进 generation，因此任何在飞的后台结果都会被判为过期并丢弃。
fn reload_blocking(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (key, repo) = {
        let mut s = st.lock().unwrap();
        let key = s.bump_reload_gen();
        s.reload_pending = false;
        (key, s.repo.clone())
    };
    let (kind, favorite) = filter_kind(key.filter);
    let result = {
        let repo = repo.lock().unwrap();
        repo.list(&ListQuery {
            keyword: key.keyword.clone(),
            kind,
            favorite,
            limit: 20,
            offset: 0,
        })
    };
    match result {
        Ok(res) => apply_reload_result(ui, st, &key, res),
        Err(e) => eprintln!("list failed: {e}"),
    }
}

/// 追加下一页。SQLite 查询在后台线程执行；结果回到 UI 线程时用 ListQueryKey 校验
/// generation / filter / keyword，再核对 offset 与页面，避免慢查询把旧列表的结果
/// 插进当前列表。
///
/// 内容高度不足一屏时 ListView 没有可滚动余量，near-end 永远不会触发；因此视口变化
/// 与各类结果回调都要能按需补页（见 viewport_needs_fill / maybe_fill_viewport）。
fn viewport_needs_fill(
    page: i32,
    loaded: usize,
    total: i64,
    content_h: f32,
    viewport_h: f32,
    reloading: bool,
) -> bool {
    page == PAGE_MAIN
        && (loaded as i64) < total
        && !reloading
        && viewport_h > 0.0
        && content_h <= viewport_h
}

/// 视口变化（尤其窗口被拉大）后补页。load_more 自带 reload_in_flight /
/// LIST_LOADING_MORE 闸门，重复调用会直接返回，因此不会形成补页循环。
fn maybe_fill_viewport(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (page, loaded, total, reloading) = {
        let s = st.lock().unwrap();
        (
            s.page,
            s.items.len(),
            s.total,
            s.reload_in_flight || s.reload_pending,
        )
    };
    if viewport_needs_fill(
        page,
        loaded,
        total,
        ui.get_main_content_height(),
        ui.get_main_viewport_height(),
        reloading,
    ) {
        load_more(ui, st);
    }
}

fn load_more(ui: &AppWindow, st: &Arc<Mutex<State>>) {
    let (key, offset, total, repo) = {
        let s = st.lock().unwrap();
        // 列表正在重载时不为旧列表补页：分页参数取自当前 State 的筛选条件，而 items
        // 还是上一份结果，继续查会拼出“新筛选的下一页 + 旧列表”的混合视图。
        if s.reload_in_flight || s.reload_pending {
            return;
        }
        (s.list_query_key(), s.items.len(), s.total, s.repo.clone())
    };
    if LIST_LOADING_MORE.swap(true, Ordering::SeqCst) {
        return;
    }
    if offset as i64 >= total {
        LIST_LOADING_MORE.store(false, Ordering::SeqCst);
        return;
    }
    let (kind, favorite) = filter_kind(key.filter);
    let weak = ui.as_weak();
    let st = st.clone();
    std::thread::spawn(move || {
        let result = {
            let repo = repo.lock().unwrap();
            repo.list(&ListQuery {
                keyword: key.keyword.clone(),
                kind,
                favorite,
                limit: 20,
                offset: offset as i64,
            })
        };
        if slint::invoke_from_event_loop(move || {
            let mut underfilled = false;
            let mut accepted = false;
            let mut ui_for_retry: Option<AppWindow> = None;
            if let Some(ui) = weak.upgrade() {
                let valid = {
                    let s = st.lock().unwrap();
                    key.is_current(s.reload_gen, s.filter, &s.keyword)
                        && s.items.len() == offset
                        && s.page == PAGE_MAIN
                };
                accepted = valid;
                if valid {
                    match result {
                        Ok(res) if !res.items.is_empty() => {
                            let mut s = st.lock().unwrap();
                            s.list_page += 1;
                            s.total = res.total;
                            s.items.extend(res.items);
                            // 分页结果同样可能是旧快照：按整表重新校正收藏覆盖。
                            UI_FLAGS.with(|cell| {
                                reapply_favorite_overrides(
                                    &mut s.items,
                                    &mut cell.borrow_mut().favorite,
                                )
                            });
                            drop(s);
                            // 追加一页走增量路径：只重建受影响的尾段；无法安全增量时
                            // （布局签名/前缀边界不一致）回退到全量 render_items。
                            let h = append_items_incremental(&ui, &st, offset)
                                .unwrap_or_else(|| render_items(&ui, &st));
                            let more = {
                                let s = st.lock().unwrap();
                                (s.items.len() as i64) < s.total
                            };
                            underfilled = more && h <= ui.get_main_viewport_height();
                        }
                        Ok(_) => {}
                        Err(e) => eprintln!("load_more failed: {e}"),
                    }
                }
                ui_for_retry = Some(ui);
            }
            // 旧 generation 的响应同样要释放闸门，否则新列表再也补不了页。
            LIST_LOADING_MORE.store(false, Ordering::SeqCst);
            if underfilled {
                if let Some(ui) = weak.upgrade() {
                    load_more(&ui, &st);
                }
            } else if !accepted {
                // 被丢弃的分页结果可能让新列表停在不足一屏的状态；这时没有滚动条就
                // 永远不会再触发 near-end，所以释放闸门后按当前列表补一次。
                if let Some(ui) = ui_for_retry {
                    maybe_fill_viewport(&ui, &st);
                }
            }
        })
        .is_err()
        {
            // 事件循环已退出：回调永远不会执行，这里必须释放分页闸门，
            // 否则 LIST_LOADING_MORE 会永远停在 true。
            LIST_LOADING_MORE.store(false, Ordering::SeqCst);
        }
    });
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
    // 开发/截图钩子（detail-code / detail-image / menu / ARPEGGIO_START_FILTER）依赖
    // reload 返回时列表已就绪，只有这些启动路径走同步读取；正常显示走异步 reload。
    let dev_page = std::env::var("ARPEGGIO_START_PAGE").ok();
    let dev_filter = std::env::var("ARPEGGIO_START_FILTER").ok();
    let dev_needs_items = matches!(
        dev_page.as_deref(),
        Some("detail-code") | Some("detail-image") | Some("menu")
    ) || dev_filter.is_some();
    if dev_needs_items {
        reload_blocking(ui, st);
    } else {
        reload(ui, st);
    }
    // 仅开发/截图用：ARPEGGIO_START_PAGE=emoji|settings 可直接打开对应页面
    match dev_page.as_deref() {
        Some("export-diagnostics") => {
            export_diagnostics(ui, st);
        }
        Some("emoji") => {
            {
                st.lock().unwrap().page = PAGE_EMOJI;
            }
            ui.set_page(PAGE_EMOJI);
            fill_emoji(ui, st);
        }
        Some("settings") => {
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
        Some("detail-code") => {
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
                    // 开发钩子的整表替换同样要先校正收藏覆盖，保持与异步 reload 一致。
                    {
                        let mut s = st.lock().unwrap();
                        s.items = res.items;
                        UI_FLAGS.with(|cell| {
                            reapply_favorite_overrides(
                                &mut s.items,
                                &mut cell.borrow_mut().favorite,
                            )
                        });
                    }
                    details_for(ui, st, id);
                }
            }
        }
        Some("detail-image") => {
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
        Some("menu") => {
            let id = { st.lock().unwrap().items.first().map(|i| i.id).unwrap_or(-1) };
            if id > 0 {
                open_context_menu(ui, st, id, 330.0, 230.0, false);
            }
        }
        _ => {}
    }
    // 仅供开发/截图验证：ARPEGGIO_START_FILTER=0..6 可直接打开对应筛选页。
    if let Some(v) = dev_filter {
        if let Ok(f) = v.parse::<usize>() {
            let f = f.min(6);
            {
                let mut s = st.lock().unwrap();
                s.filter = f;
                s.page = PAGE_MAIN;
            }
            ui.set_filter(f as i32);
            ui.set_page(PAGE_MAIN);
            reload_blocking(ui, st);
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
        // 写库失败就不能做乐观更新：否则内存里的星标会和数据库长期不一致。
        if let Err(e) = repo.set_favorite(id, !cur) {
            eprintln!("set_favorite {id}: {e}");
            return;
        }
    }
    // 收藏筛选下取消收藏会让条目移出列表（成员变化），必须走 reload。
    // 其它筛选下成员与排序都不依赖 favorite（storage 只改 favorite 列，不动 updated_at，
    // 排序仍是 pinned DESC, updated_at DESC），所以只更新内存与当前窗口的星标即可。
    // 注意：此时可能已有一份读到旧 favorite 的异步 reload 在飞，UI_FLAGS.favorite
    // 会一直保留到某次查询结果与它一致，整表/分页写回都会重新应用它。
    let favorites_filter = { st.lock().unwrap().filter == 1 };
    if favorites_filter {
        reload(ui, st);
        return;
    }
    let in_items = {
        let mut s = st.lock().unwrap();
        match s.items.iter_mut().find(|i| i.id == id) {
            Some(it) => {
                it.favorite = !cur;
                true
            }
            None => false,
        }
    };
    if in_items {
        UI_FLAGS.with(|cell| {
            cell.borrow_mut().favorite.insert(id, !cur);
        });
    }
    refresh_window_flags(ui, st);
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
            s.thumb_pending.remove(id);
            s.thumb_failed.remove(id);
            s.items.retain(|i| i.id != *id);
        }
        s.multi.retain(|x| !ids.contains(x));
        if ids.contains(&s.selected_id) {
            s.selected_id = -1;
        }
    }
    THUMB_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        for id in ids {
            cache.remove(*id);
        }
    });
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
    // 右键只改选中集合：窗口局部刷新即可，不必全量重建列表。
    refresh_window_flags(ui, st);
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
        let initial = THUMB_CACHE.with(|cache| cache.borrow_mut().get(id).cloned());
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
                // 只清空选择：窗口局部刷新，保留滚动位置与缩略图。
                refresh_window_flags(ui, st);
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
            // 纯 UI 选中变化：ItemView 的多选字段没变，只同步根属性（不重发窗口模型）。
            let selected_count = if s.multi.is_empty() {
                1
            } else {
                s.multi.len() as i32
            };
            drop(s);
            ui.set_selected_id(id as i32);
            ui.set_selected_count(selected_count);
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
        // 优先使用 OpenGL（FemtoVG）渲染器：手动窗口化后每帧仍要画整个窗口，
        // 软件光栅在 60fps 滚动时 CPU 占用高且掉帧；GPU 渲染能显著提高滚动帧率。
        match slint::BackendSelector::new()
            .renderer_name("femtovg".into())
            .select()
        {
            Ok(()) => crate::logging::info("renderer=femtovg"),
            Err(e) => {
                crate::logging::info(&format!("femtovg renderer unavailable: {e}"));
                match slint::BackendSelector::new()
                    .renderer_name("software".into())
                    .select()
                {
                    Ok(()) => crate::logging::info("renderer=software(fallback)"),
                    Err(e2) => {
                        crate::logging::info(&format!("software renderer unavailable: {e2}"))
                    }
                }
            }
        }
    }
    let ui = match AppWindow::new() {
        Ok(ui) => ui,
        Err(e) => {
            // renderer 已通过 BackendSelector 选定，这里失败不会再自动回退 software；
            // 至少把可用的人工兜底写进日志，避免只看到一个裸错误。
            crate::logging::info(&format!(
                "window_create_failed: {e} (renderer already selected; retry with SLINT_BACKEND=winit-software if the GPU backend is the cause)"
            ));
            return Err(anyhow::anyhow!("slint new: {e}"));
        }
    };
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
        thumb_pending: HashSet::new(),
        thumb_failed: HashSet::new(),
        thumb_tx: None,
        emoji: emoji_data.entries,
        emoji_cats: emoji_data.cats,
        emoji_cat: 0,
        emoji_skin: 0,
        list_page: 1,
        reload_gen: 0,
        reload_in_flight: false,
        reload_pending: false,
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
        spawn_thumb_worker(rx, ui.as_weak(), st.clone(), repo.clone());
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
        ui.on_viewport_scrolled(move || {
            if let Some(ui) = weak.upgrade() {
                if apply_virtual_window(&ui, false) {
                    schedule_visible_thumbs(&st);
                }
                // 窗口被拉大后内容可能不足一屏：这时没有滚动条，ListView 不会再发
                // near-end，只能在这里按视口高度补页。
                maybe_fill_viewport(&ui, &st);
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
                // Ctrl+点击只改选择集合：窗口局部刷新。
                refresh_window_flags(&ui, &st);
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
                            s.thumb_pending.clear();
                            s.thumb_failed.clear();
                            s.multi.clear();
                        }
                        clear_thumb_cache();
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
                // 点击只改选择：窗口局部刷新，不重建整个列表。
                refresh_window_flags(&ui, &st);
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
                // 双击只改选择：窗口局部刷新，不重建整个列表。
                refresh_window_flags(&ui, &st);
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
    use super::{
        append_group_layout, clamp_main_scroll_y, clear_enter_anim, compute_group_kinds,
        decode_image_rgba, file_image_path_from_repo, hydrate_window_thumbs, image_from_rgba,
        image_grid_layout, incremental_thumb_candidates, item_count_model, layout_all_groups,
        looks_like_svg, make_view, plan_incremental_append, prefix_layout_drift,
        preview_is_image_file, reapply_favorite_overrides, reconcile_window_flags,
        thumb_image_bytes, version_gt, viewport_needs_fill, window_group_range,
        window_needs_resend, ByteBudgetCache, Cipher, ClipItem, Image, ItemGroupView, ItemView,
        ListQueryKey, Model, ModelRc, Repo, VecModel, PAGE_MAIN, PAGE_SETTINGS, THUMB_BUDGET_BYTES,
        THUMB_CACHE, UI_FLAGS,
    };
    use std::collections::{HashMap, HashSet};

    fn test_view(id: i32, multi: bool, favorite: bool) -> ItemView {
        ItemView {
            id,
            kind: "text".into(),
            meta: "meta".into(),
            preview: "preview".into(),
            multi_selected: multi,
            favorite,
            pinned: true,
            is_image: false,
            image_thumb: true,
            is_file: false,
            is_link: false,
            has_note: false,
            thumb: Image::default(),
            row_height: 52.0,
            card_width: 108.0,
            group_kind: "text".into(),
            meta_short: "ms".into(),
            enter_anim: false,
            enter_delay: 0,
        }
    }

    /// 纯 UI 状态刷新只允许改 multi-selected / favorite：结构、缩略图标记、几何都不能被动。
    #[test]
    fn window_flag_reconcile_only_touches_selection_and_favorite() {
        let group = ItemGroupView {
            kind: "texts".into(),
            height: 104.0,
            cols: 1,
            card_width: 108.0,
            items: ModelRc::new(VecModel::from(vec![
                test_view(1, false, false),
                test_view(2, true, false),
            ])),
            gap_top: 8.0,
            gap_bottom: 8.0,
            round_top: true,
            round_bottom: true,
            offset_y: 0.0,
        };
        let mut window = vec![group];
        UI_FLAGS.with(|cell| {
            let mut f = cell.borrow_mut();
            f.sync_multi(&[1]);
            f.favorite.insert(2, true);
        });
        assert!(
            reconcile_window_flags(&mut window),
            "快照确有差异时返回 true（refresh 才重发窗口模型）"
        );
        let items = &window[0].items;
        assert_eq!(items.row_count(), 2);
        let first = items.row_data(0).unwrap();
        let second = items.row_data(1).unwrap();
        assert!(
            first.multi_selected && !second.multi_selected,
            "多选标记来自快照"
        );
        assert!(!first.favorite && second.favorite, "收藏覆盖只改被翻转的项");
        assert!(
            first.image_thumb && second.image_thumb,
            "缩略图标记必须保留"
        );
        assert!(first.pinned && second.pinned, "置顶标记不属于本次刷新");
        assert_eq!((first.row_height, first.card_width), (52.0, 108.0));
        assert_eq!(window[0].height, 104.0);
        // 模拟 Esc 清空选择：再次校正应把多选标记清掉，其余字段保持。
        UI_FLAGS.with(|cell| cell.borrow_mut().sync_multi(&[]));
        assert!(reconcile_window_flags(&mut window));
        let cleared = window[0].items.row_data(0).unwrap();
        assert!(!cleared.multi_selected);
        assert!(cleared.image_thumb && cleared.pinned);
        // 已与快照一致：不得再报告 changed，refresh 不应重发窗口模型。
        assert!(!reconcile_window_flags(&mut window));
        UI_FLAGS.with(|cell| {
            let mut f = cell.borrow_mut();
            f.multi.clear();
            f.favorite.clear();
        });
    }

    #[test]
    fn stale_list_query_results_are_rejected() {
        let key = ListQueryKey {
            gen: 3,
            filter: 2,
            keyword: "rust".into(),
        };
        assert!(key.is_current(3, 2, "rust"));
        // 任一项不一致都必须丢弃后台结果，不能把旧筛选写进新列表。
        assert!(!key.is_current(4, 2, "rust"), "generation 变化后必须丢弃");
        assert!(!key.is_current(3, 3, "rust"), "筛选变化后必须丢弃");
        assert!(!key.is_current(3, 2, "rus"), "关键词变化后必须丢弃");
        // generation 回绕不影响相等判定。
        let wrapped = ListQueryKey {
            gen: u64::MAX,
            ..key
        };
        assert!(wrapped.is_current(u64::MAX, 2, "rust"));
        assert!(!wrapped.is_current(0, 2, "rust"));
    }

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

    #[test]
    fn thumb_cache_evicts_by_byte_budget_in_lru_order() {
        let mut cache: ByteBudgetCache<u32> = ByteBudgetCache::new(12);
        let none = HashSet::<i64>::new();
        assert!(cache.insert(1, 10, 4, &none).is_empty());
        assert!(cache.insert(2, 20, 4, &none).is_empty());
        assert!(cache.insert(3, 30, 4, &none).is_empty());
        assert_eq!(cache.total_bytes, 12);
        // get 把 1 提到 MRU，淘汰应从 2 开始，而不是只看插入顺序。
        assert_eq!(cache.get(1).copied(), Some(10));
        let evicted = cache.insert(4, 40, 4, &none);
        assert_eq!(evicted, vec![2]);
        assert!(!cache.contains(2));
        assert!(cache.contains(1) && cache.contains(3) && cache.contains(4));
        assert_eq!(cache.total_bytes, 12);
        assert_eq!(cache.entries.len(), 3);
        // 更新已有 id 不重复计费，并把它提到 MRU。
        assert!(cache.insert(1, 11, 4, &none).is_empty());
        assert_eq!(cache.total_bytes, 12);
        assert_eq!(cache.order.back().copied(), Some(1));
        assert_eq!(cache.get(1).copied(), Some(11));
        // 单项就超过预算时会被逐出，字节计数归零，不留幽灵条目。
        let evicted = cache.insert(5, 50, 16, &none);
        assert_eq!(evicted, vec![3, 4, 1, 5]);
        assert!(!cache.contains(5));
        assert_eq!(cache.total_bytes, 0);
    }

    #[test]
    fn thumb_cache_protects_visible_window_and_trims_later() {
        let mut cache: ByteBudgetCache<u32> = ByteBudgetCache::new(8);
        let none = HashSet::<i64>::new();
        assert!(cache.insert(1, 10, 4, &none).is_empty());
        assert!(cache.insert(2, 20, 4, &none).is_empty());
        let pinned1: HashSet<i64> = [1].into_iter().collect();
        let evicted = cache.insert(3, 30, 4, &pinned1);
        assert_eq!(evicted, vec![2]);
        assert!(cache.contains(1) && cache.contains(3));
        assert_eq!(cache.total_bytes, 8);
        // 可见窗口全部被保护时宁可暂时超预算，也不清掉正在显示的缩略图。
        let pinned_all: HashSet<i64> = [1, 3, 4].into_iter().collect();
        assert!(cache.insert(4, 40, 4, &pinned_all).is_empty());
        assert_eq!(cache.total_bytes, 12);
        assert!(cache.total_bytes > cache.budget_bytes);
        assert!(cache.trim(&pinned_all).is_empty());
        assert_eq!(cache.total_bytes, 12);
        // 滚走之后保护解除：trim 以字节预算为准淘汰最久未用的非保护项。
        let pinned_next: HashSet<i64> = [4].into_iter().collect();
        assert_eq!(cache.trim(&pinned_next), vec![1]);
        assert_eq!(cache.total_bytes, 8);
        assert!(!cache.contains(1));
        assert!(cache.contains(3) && cache.contains(4));
        // 新结果在窗口外插入时，也会按 LRU 立刻归还预算。
        let evicted = cache.insert(5, 50, 4, &pinned_next);
        assert_eq!(evicted, vec![3]);
        assert_eq!(cache.total_bytes, 8);
        assert!(cache.contains(4) && cache.contains(5));
    }

    #[test]
    fn thumb_cache_evicted_or_removed_id_is_a_plain_miss() {
        let mut cache: ByteBudgetCache<u32> = ByteBudgetCache::new(8);
        let none = HashSet::<i64>::new();
        cache.insert(1, 10, 4, &none);
        cache.insert(2, 20, 4, &none);
        assert_eq!(cache.remove(1), Some(10));
        assert_eq!(cache.remove(1), None);
        assert_eq!(cache.total_bytes, 4);
        assert!(!cache.contains(1));
        // 删除索引后同一 id 可以重新插入（旧“已就绪”状态不残留）。
        assert!(cache.insert(1, 11, 4, &none).is_empty());
        assert_eq!(cache.total_bytes, 8);
        // 预算淘汰 2 后它同样只是 miss，可再次加载并进入缓存。
        let pinned_first: HashSet<i64> = [1, 3].into_iter().collect();
        let evicted = cache.insert(3, 30, 4, &pinned_first);
        assert_eq!(evicted, vec![2]);
        assert!(!cache.contains(2));
        let pinned_all: HashSet<i64> = [1, 2, 3].into_iter().collect();
        assert!(cache.insert(2, 22, 4, &pinned_all).is_empty());
        assert_eq!(cache.total_bytes, 12);
        assert!(cache.contains(2));
        cache.clear();
        assert_eq!(cache.total_bytes, 0);
        assert!(cache.entries.is_empty() && cache.order.is_empty());
        assert!(!cache.contains(1));
    }

    #[test]
    fn thumb_byte_budget_is_counted_from_decoded_rgba_pixels() {
        let (w, h) = (3u32, 2u32);
        let raw = vec![0u8; (w * h * 4) as usize];
        let img = image_from_rgba(w, h, &raw);
        let size = img.size();
        assert_eq!((size.width, size.height), (w, h));
        assert_eq!(thumb_image_bytes(size.width, size.height), 24);
        assert_eq!(thumb_image_bytes(w, h), raw.len());
        // 预算按解码后的 Image 像素计（不是未解码大图/压缩文件大小），
        // 至少能容纳一张 280px 上限缩略图，并封顶在 32MiB。
        assert_eq!(THUMB_BUDGET_BYTES % 4, 0);
        assert!(THUMB_BUDGET_BYTES >= thumb_image_bytes(280, 280));
        assert!(THUMB_BUDGET_BYTES <= 32 * 1024 * 1024);
        let mut cache: ByteBudgetCache<Image> = ByteBudgetCache::new(THUMB_BUDGET_BYTES);
        let none = HashSet::<i64>::new();
        assert!(cache
            .insert(7, img, thumb_image_bytes(w, h), &none)
            .is_empty());
        assert_eq!(cache.total_bytes, thumb_image_bytes(w, h));
        assert!(cache.contains(7));
    }

    #[test]
    fn window_hydration_refreshes_from_cache_and_drops_evicted_thumb() {
        let group = ItemGroupView {
            kind: "texts".into(),
            height: 104.0,
            cols: 1,
            card_width: 108.0,
            items: ModelRc::new(VecModel::from(vec![
                test_view(1, false, false),
                test_view(2, false, false),
            ])),
            gap_top: 0.0,
            gap_bottom: 0.0,
            round_top: true,
            round_bottom: true,
            offset_y: 0.0,
        };
        let mut window = vec![group];
        let none = HashSet::<i64>::new();
        THUMB_CACHE.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.clear();
            let img1 = image_from_rgba(2, 2, &vec![255u8; 16]);
            let img2 = image_from_rgba(3, 2, &vec![128u8; 24]);
            assert!(cache.insert(1, img1, 16, &none).is_empty());
            assert!(cache.insert(2, img2, 24, &none).is_empty());
        });
        hydrate_window_thumbs(&mut window);
        let first = window[0].items.row_data(0).unwrap();
        let second = window[0].items.row_data(1).unwrap();
        assert_eq!(
            (first.thumb.size().width, first.thumb.size().height),
            (2, 2)
        );
        assert_eq!(
            (second.thumb.size().width, second.thumb.size().height),
            (3, 2)
        );
        assert!(first.image_thumb && second.image_thumb);
        // 缓存淘汰后再次 hydration：旧窗口里的 Image 引用必须被清掉，不能延长其寿命。
        THUMB_CACHE.with(|cache| {
            cache.borrow_mut().remove(1);
        });
        hydrate_window_thumbs(&mut window);
        let first = window[0].items.row_data(0).unwrap();
        let second = window[0].items.row_data(1).unwrap();
        assert_eq!(
            (first.thumb.size().width, first.thumb.size().height),
            (0, 0)
        );
        assert_eq!(
            (second.thumb.size().width, second.thumb.size().height),
            (3, 2)
        );
        THUMB_CACHE.with(|cache| cache.borrow_mut().clear());
    }

    fn test_item(id: i64, favorite: bool) -> ClipItem {
        ClipItem {
            id,
            hash: format!("hash-{id}"),
            kind: "text".into(),
            preview: format!("preview-{id}"),
            image_path: String::new(),
            size: 0,
            char_count: 0,
            language: String::new(),
            pinned: false,
            favorite,
            note: String::new(),
            source_app: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    /// P1：写库后的乐观收藏必须挡住“先于写库发出、读到旧值”的旧快照。
    #[test]
    fn stale_snapshot_does_not_revert_optimistic_favorite() {
        let mut items = vec![test_item(1, false), test_item(2, false)];
        let mut overrides = HashMap::from([(1, true)]);
        assert_eq!(
            reapply_favorite_overrides(&mut items, &mut overrides),
            1,
            "只有被翻转的条目需要改写"
        );
        assert!(items[0].favorite, "旧快照不能把星标回退成未收藏");
        assert!(!items[1].favorite, "未翻转的条目不受影响");
        assert_eq!(
            overrides.get(&1),
            Some(&true),
            "列表仍是旧快照，覆盖要留到数据确认新值"
        );
    }

    /// P1：写库后的新查询结果（favorite=true）回来时收藏要保留，覆盖随之退休。
    #[test]
    fn fresh_snapshot_keeps_favorite_and_retires_confirmed_override() {
        let mut items = vec![test_item(1, true)];
        let mut overrides = HashMap::from([(1, true)]);
        assert_eq!(reapply_favorite_overrides(&mut items, &mut overrides), 0);
        assert!(items[0].favorite, "新结果里的收藏不能丢");
        assert!(overrides.is_empty(), "数据库新值已回到列表，覆盖完成使命");
        // 再跑一次是空操作：覆盖已清，列表值保持不变。
        assert_eq!(reapply_favorite_overrides(&mut items, &mut overrides), 0);
        assert!(items[0].favorite);
    }

    /// P1：条目已不在结果里（被筛掉/删除）时覆盖落点消失，要丢弃。
    #[test]
    fn favorite_override_is_dropped_when_item_leaves_list() {
        let mut items = vec![test_item(2, false)];
        let mut overrides = HashMap::from([(1, true)]);
        assert_eq!(reapply_favorite_overrides(&mut items, &mut overrides), 0);
        assert!(overrides.is_empty(), "落点消失的覆盖没有意义");
        assert!(!items[0].favorite, "其余条目保持数据库值");
    }

    /// P3：只有“主页面 + 还有更多 + 不足一屏 + 无重载”才补页。
    #[test]
    fn viewport_fill_only_for_underfilled_main_list_with_more_pages() {
        assert!(viewport_needs_fill(PAGE_MAIN, 20, 40, 300.0, 600.0, false));
        // 内容已超过视口：交给滚动 / near-end，不额外补页。
        assert!(!viewport_needs_fill(PAGE_MAIN, 20, 40, 601.0, 600.0, false));
        // 没有更多数据。
        assert!(!viewport_needs_fill(PAGE_MAIN, 40, 40, 300.0, 600.0, false));
        // 有重载在飞 / 待发：先让重载收敛，别用旧筛选补页。
        assert!(!viewport_needs_fill(PAGE_MAIN, 20, 40, 300.0, 600.0, true));
        // 非主页面（表情 / 设置）不补主列表。
        assert!(!viewport_needs_fill(
            PAGE_SETTINGS,
            20,
            40,
            300.0,
            600.0,
            false
        ));
        // 视口高度未知（还没 layout）不触发。
        assert!(!viewport_needs_fill(PAGE_MAIN, 20, 40, 300.0, 0.0, false));
        // 内容高度恰好等于视口：没有滚动余量，同样需要补页。
        assert!(viewport_needs_fill(PAGE_MAIN, 20, 40, 600.0, 600.0, false));
    }

    /// P2：file 行只有“单行且看起来是图片文件名”的 preview 才值得读库解密。
    #[test]
    fn file_preview_detection_requires_single_image_name() {
        assert!(preview_is_image_file("photo.png"));
        assert!(preview_is_image_file("archive/My Pic.JPEG"));
        assert!(!preview_is_image_file(""), "空 preview 不是图片文件");
        assert!(!preview_is_image_file("notes.txt"));
        assert!(!preview_is_image_file("a.png\nb.png"), "多行不是单文件");
        assert!(!preview_is_image_file("\nphoto.png"), "空首行不是文件名");
    }

    /// P2：worker 侧从加密 content 解出图片路径（不依赖 preview，不持 State 锁）。
    #[test]
    fn file_image_path_resolution_reads_encrypted_content() {
        let dir = std::env::temp_dir().join(format!("arpeggio-app-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo::open(
            &dir.join("test.db"),
            &dir.join("images"),
            Cipher::new(&[3u8; 32]).unwrap(),
        )
        .unwrap();
        let item = repo
            .save_capture(
                "file",
                b"C:\\pics\\a.png  \nsecond line".to_vec(),
                "a.png",
                17,
                1,
                "",
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            file_image_path_from_repo(&repo, item.id).as_deref(),
            Some("C:\\pics\\a.png"),
            "取解密后首行并 trim，而不是 preview"
        );
        // 找不到的记录不能 panic，也不能编造路径。
        assert_eq!(file_image_path_from_repo(&repo, item.id + 1000), None);
        // 首行为空 = 没有可用的图片路径。
        let empty = repo
            .save_capture("file", b"\nC:\\pics\\b.png".to_vec(), "b.png", 17, 1, "")
            .unwrap()
            .unwrap();
        assert_eq!(file_image_path_from_repo(&repo, empty.id), None);
        drop(repo);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn test_kind_item(id: i64, kind: &str) -> ClipItem {
        let mut it = test_item(id, false);
        it.kind = kind.into();
        it.preview = format!("{kind}-{id}");
        it
    }

    fn view_for_test(
        items: &[ClipItem],
        kinds: &[&'static str],
        multi: &HashSet<i64>,
    ) -> Vec<ItemView> {
        items
            .iter()
            .enumerate()
            .map(|(idx, it)| {
                make_view(
                    it,
                    it.kind == "image",
                    multi.contains(&it.id),
                    kinds[idx],
                    "zh",
                    false,
                    0,
                )
            })
            .collect()
    }

    struct TestLayout {
        groups: Vec<ItemGroupView>,
        geom: HashMap<i64, (f32, f32)>,
        height: f32,
    }

    fn full_test_layout(items: &[ClipItem], multi: &HashSet<i64>) -> TestLayout {
        let kinds = compute_group_kinds(items);
        let views = view_for_test(items, &kinds, multi);
        let (groups, geom, height) = layout_all_groups(&views, &kinds);
        TestLayout {
            groups,
            geom,
            height,
        }
    }

    fn append_test_layout(
        layout: &mut TestLayout,
        items: &[ClipItem],
        old_len: usize,
        multi: &HashSet<i64>,
    ) -> bool {
        let Some(plan) = plan_incremental_append(&items[..old_len], &items[old_len..]) else {
            return false;
        };
        let suffix = &items[plan.from..];
        let kinds = compute_group_kinds(suffix);
        let views = view_for_test(suffix, &kinds, multi);
        let Some((_cut, geom, height)) = append_group_layout(
            &mut layout.groups,
            &views,
            &kinds,
            plan.from,
            plan.continues_text_run,
        ) else {
            return false;
        };
        layout.geom.extend(geom);
        layout.height = height;
        true
    }

    #[derive(Debug, Clone, PartialEq)]
    struct GroupSnapshot {
        kind: String,
        height: f32,
        cols: i32,
        card_width: f32,
        gap_top: f32,
        gap_bottom: f32,
        round_top: bool,
        round_bottom: bool,
        offset_y: f32,
        ids: Vec<i32>,
        item_group_kinds: Vec<String>,
        item_row_heights: Vec<f32>,
        item_card_widths: Vec<f32>,
        item_multi: Vec<bool>,
        item_favorite: Vec<bool>,
    }

    fn snapshot_groups(groups: &[ItemGroupView]) -> Vec<GroupSnapshot> {
        groups
            .iter()
            .map(|g| {
                let n = g.items.row_count();
                let mut ids = Vec::with_capacity(n);
                let mut item_group_kinds = Vec::with_capacity(n);
                let mut item_row_heights = Vec::with_capacity(n);
                let mut item_card_widths = Vec::with_capacity(n);
                let mut item_multi = Vec::with_capacity(n);
                let mut item_favorite = Vec::with_capacity(n);
                for k in 0..n {
                    let it = g.items.row_data(k).expect("group item");
                    ids.push(it.id);
                    item_group_kinds.push(it.group_kind.to_string());
                    item_row_heights.push(it.row_height);
                    item_card_widths.push(it.card_width);
                    item_multi.push(it.multi_selected);
                    item_favorite.push(it.favorite);
                }
                GroupSnapshot {
                    kind: g.kind.to_string(),
                    height: g.height,
                    cols: g.cols,
                    card_width: g.card_width,
                    gap_top: g.gap_top,
                    gap_bottom: g.gap_bottom,
                    round_top: g.round_top,
                    round_bottom: g.round_bottom,
                    offset_y: g.offset_y,
                    ids,
                    item_group_kinds,
                    item_row_heights,
                    item_card_widths,
                    item_multi,
                    item_favorite,
                }
            })
            .collect()
    }

    fn assert_layouts_equal(actual: &TestLayout, expected: &TestLayout) {
        assert_eq!(
            snapshot_groups(&actual.groups),
            snapshot_groups(&expected.groups),
            "增量追加后的 group 元数据与 ItemView 布局字段必须与全量重建一致"
        );
        assert_eq!(actual.geom, expected.geom, "item_geom 必须与全量重建一致");
        assert_eq!(actual.height.to_bits(), expected.height.to_bits());
    }

    /// 追加文本：旧末尾单条文本从 single 变成 texts run，旧视图的 group_kind/行高要重建。
    #[test]
    fn append_text_single_becomes_run_matches_full_rebuild() {
        let multi = HashSet::from([4i64]);
        let mut items = vec![
            test_kind_item(1, "link"),
            test_kind_item(2, "image"),
            test_kind_item(3, "text"),
        ];
        let old_len = items.len();
        let mut inc = full_test_layout(&items, &multi);
        let prefix_before = snapshot_groups(&inc.groups);
        let prefix_models: Vec<_> = inc.groups.iter().map(|g| g.items.clone()).collect();
        assert_eq!(inc.groups[2].kind, "single");
        items.extend([test_kind_item(4, "text"), test_kind_item(5, "text")]);
        assert!(append_test_layout(&mut inc, &items, old_len, &multi));
        let full = full_test_layout(&items, &multi);
        assert_layouts_equal(&inc, &full);
        assert_eq!(inc.groups.len(), 3);
        assert_eq!(inc.groups[2].kind, "texts");
        assert_eq!(
            snapshot_groups(&inc.groups[..2]),
            prefix_before[..2].to_vec()
        );
        for (i, model) in prefix_models.iter().take(2).enumerate() {
            assert_eq!(
                inc.groups[i].items, *model,
                "前缀 group {i} 的模型应原样保留"
            );
        }
        let old_text_view = inc.groups[2].items.row_data(0).unwrap();
        assert_eq!(old_text_view.id, 3);
        assert_eq!(
            old_text_view.group_kind, "text",
            "旧 single 文本要改判为 texts 成员"
        );
    }

    /// 追加文本跨 chunk：只剩最后一块及其后的新块需要重算，旧 run 的 round_top 语义要延续。
    #[test]
    fn append_text_crossing_chunk_boundary_only_rebuilds_last_chunk() {
        let multi = HashSet::new();
        let mut items = vec![test_kind_item(1, "link")];
        items.extend((2..=13).map(|id| test_kind_item(id, "text"))); // 12 条文本 -> 8 + 4
        assert_eq!(items.len(), 13);
        let old_len = items.len();
        let mut inc = full_test_layout(&items, &multi);
        assert_eq!(inc.groups.len(), 3);
        assert_eq!(inc.groups[1].items.row_count(), 8);
        assert!(inc.groups[1].round_top);
        assert_eq!(inc.groups[2].items.row_count(), 4);
        assert!(!inc.groups[2].round_top);
        let prefix_before = snapshot_groups(&inc.groups[..2]);
        let first_model = inc.groups[0].items.clone();
        let first_chunk_model = inc.groups[1].items.clone();
        items.extend((14..=22).map(|id| test_kind_item(id, "text"))); // +9 -> 共 21
        let plan = plan_incremental_append(&items[..old_len], &items[old_len..]).unwrap();
        assert_eq!(plan.from, 9, "run 起点 1 + 8：只需从最后一个旧 chunk 开始");
        assert!(
            plan.continues_text_run,
            "从 run 中间开始，首块 round_top 必须为 false"
        );
        assert!(append_test_layout(&mut inc, &items, old_len, &multi));
        let full = full_test_layout(&items, &multi);
        assert_layouts_equal(&inc, &full);
        assert_eq!(inc.groups.len(), 4);
        assert_eq!(snapshot_groups(&inc.groups[..2]), prefix_before);
        assert_eq!(inc.groups[0].items, first_model);
        assert_eq!(inc.groups[1].items, first_chunk_model);
        assert_eq!(inc.groups[2].items.row_count(), 8);
        assert!(!inc.groups[2].round_top);
        assert!(!inc.groups[2].round_bottom);
        assert_eq!(inc.groups[2].gap_bottom, 0.0);
        assert_eq!(inc.groups[3].items.row_count(), 5);
        assert!(!inc.groups[3].round_top);
        assert!(inc.groups[3].round_bottom);
        assert_eq!(inc.groups[3].gap_bottom, 8.0);
    }

    /// 追加图片：整个末尾图片 run 的网格列数/卡片宽度会变，必须整段重排并刷新几何。
    #[test]
    fn append_images_recomputes_whole_trailing_run_layout() {
        let multi = HashSet::new();
        let mut items = vec![test_kind_item(1, "link")];
        items.extend((2..=6).map(|id| test_kind_item(id, "image"))); // 5 张
        let old_len = items.len();
        let mut inc = full_test_layout(&items, &multi);
        let (old_cols, old_card) = image_grid_layout(5);
        assert_eq!(inc.groups[1].cols as usize, old_cols);
        assert_eq!(inc.groups[1].card_width, old_card);
        let prefix_snapshot = snapshot_groups(&inc.groups[..1]);
        let prefix_model = inc.groups[0].items.clone();
        items.push(test_kind_item(7, "image")); // 6 张 -> 列数/卡片宽度变化
        let (new_cols, new_card) = image_grid_layout(6);
        assert_ne!(old_cols, new_cols, "本用例应覆盖列数变化");
        assert!(append_test_layout(&mut inc, &items, old_len, &multi));
        let full = full_test_layout(&items, &multi);
        assert_layouts_equal(&inc, &full);
        assert_eq!(inc.groups[1].cols as usize, new_cols);
        assert_eq!(inc.groups[1].card_width, new_card);
        assert_eq!(snapshot_groups(&inc.groups[..1]), prefix_snapshot);
        assert_eq!(inc.groups[0].items, prefix_model);
        for k in 0..inc.groups[1].items.row_count() {
            assert_eq!(
                inc.groups[1].items.row_data(k).unwrap().card_width,
                new_card
            );
        }
    }

    /// 追加图片还会改变 chunk 数量（cols * IMAGE_CHUNK_ROWS），不能沿用旧 chunk 边界。
    #[test]
    fn append_images_can_change_chunk_count_while_reusing_prefix() {
        let multi = HashSet::new();
        let mut items = vec![test_kind_item(1, "text"), test_kind_item(2, "text")];
        items.extend((3..=9).map(|id| test_kind_item(id, "image"))); // 7 张
        let old_len = items.len();
        let mut inc = full_test_layout(&items, &multi);
        assert_eq!(inc.groups.len(), 2);
        assert_eq!(inc.groups[1].items.row_count(), 7);
        let prefix_snapshot = snapshot_groups(&inc.groups[..1]);
        let prefix_model = inc.groups[0].items.clone();
        items.extend((10..=17).map(|id| test_kind_item(id, "image"))); // 共 15 张 -> cols=5，10 + 5
        assert!(append_test_layout(&mut inc, &items, old_len, &multi));
        let full = full_test_layout(&items, &multi);
        assert_layouts_equal(&inc, &full);
        assert_eq!(inc.groups.len(), 3);
        assert_eq!(inc.groups[1].items.row_count(), 10);
        assert_eq!(inc.groups[2].items.row_count(), 5);
        assert_eq!(snapshot_groups(&inc.groups[..1]), prefix_snapshot);
        assert_eq!(inc.groups[0].items, prefix_model);
    }

    /// 追加不同类型：旧尾段完全不参与重建（模型指针保持不变），只追加新 groups。
    #[test]
    fn append_different_kind_keeps_existing_groups_and_matches_full_rebuild() {
        let multi = HashSet::new();
        let mut items = vec![
            test_kind_item(1, "text"),
            test_kind_item(2, "text"),
            test_kind_item(3, "link"),
        ];
        let old_len = items.len();
        let mut inc = full_test_layout(&items, &multi);
        let before = snapshot_groups(&inc.groups);
        let models: Vec<_> = inc.groups.iter().map(|g| g.items.clone()).collect();
        items.extend([
            test_kind_item(4, "image"),
            test_kind_item(5, "image"),
            test_kind_item(6, "code"),
            test_kind_item(7, "code"),
        ]);
        let plan = plan_incremental_append(&items[..old_len], &items[old_len..]).unwrap();
        assert_eq!(plan.from, old_len);
        assert!(!plan.continues_text_run);
        assert!(append_test_layout(&mut inc, &items, old_len, &multi));
        let full = full_test_layout(&items, &multi);
        assert_layouts_equal(&inc, &full);
        assert_eq!(snapshot_groups(&inc.groups[..before.len()]), before);
        for (i, model) in models.iter().enumerate() {
            assert_eq!(inc.groups[i].items, *model, "旧 group {i} 不应重建");
        }
        assert!(inc.groups.iter().any(|g| g.kind == "images"));
        assert!(inc.groups.iter().any(|g| g.kind == "texts"));
    }

    /// 连续多页追加（文本 chunk 反复扩张）时，每一页都必须与全量重建一致。
    #[test]
    fn repeated_text_appends_match_full_rebuild_every_page() {
        let multi = HashSet::new();
        let mut items: Vec<ClipItem> = (1..=7).map(|id| test_kind_item(id, "text")).collect();
        let mut inc = full_test_layout(&items, &multi);
        for page in 0..3 {
            let old_len = items.len();
            let start = items.last().unwrap().id + 1;
            items.extend((start..start + 5).map(|id| test_kind_item(id, "text")));
            assert!(append_test_layout(&mut inc, &items, old_len, &multi));
            let full = full_test_layout(&items, &multi);
            assert_layouts_equal(&inc, &full);
            assert_eq!(
                snapshot_groups(&inc.groups),
                snapshot_groups(&full.groups),
                "第 {page} 页"
            );
        }
    }

    /// 混合 kind 的连续追加：图片尾段重排后继续追加文本，再切回不同类型。
    #[test]
    fn repeated_mixed_appends_match_full_rebuild_every_page() {
        let multi = HashSet::from([2i64, 6]);
        let mut items = vec![
            test_kind_item(1, "text"),
            test_kind_item(2, "text"),
            test_kind_item(3, "image"),
            test_kind_item(4, "image"),
            test_kind_item(5, "image"),
        ];
        let mut inc = full_test_layout(&items, &multi);
        let pages: [&[(&str, usize)]; 3] = [
            &[("image", 2), ("text", 2)],
            &[("text", 3), ("code", 2)],
            &[("image", 1), ("link", 1)],
        ];
        let mut next_id = 6i64;
        for (page, plan) in pages.iter().enumerate() {
            let old_len = items.len();
            for &(kind, count) in *plan {
                for _ in 0..count {
                    items.push(test_kind_item(next_id, kind));
                    next_id += 1;
                }
            }
            assert!(append_test_layout(&mut inc, &items, old_len, &multi));
            let full = full_test_layout(&items, &multi);
            assert_layouts_equal(&inc, &full);
            assert_eq!(
                snapshot_groups(&inc.groups),
                snapshot_groups(&full.groups),
                "第 {page} 页"
            );
        }
    }

    /// 不落在 group 边界的 from 必须拒绝且不产生任何修改，由调用方 fallback。
    #[test]
    fn append_layout_falls_back_on_misaligned_boundary_without_mutation() {
        let multi = HashSet::new();
        let items: Vec<ClipItem> = (1..=10).map(|id| test_kind_item(id, "text")).collect();
        let mut layout = full_test_layout(&items, &multi);
        assert_eq!(layout.groups.len(), 2);
        let before = snapshot_groups(&layout.groups);
        let model = layout.groups[0].items.clone();
        let suffix = &items[1..];
        let kinds = compute_group_kinds(suffix);
        let views = view_for_test(suffix, &kinds, &multi);
        assert!(append_group_layout(&mut layout.groups, &views, &kinds, 1, false).is_none());
        assert_eq!(snapshot_groups(&layout.groups), before);
        assert_eq!(layout.groups[0].items, model);
        // 空旧表/空新页也不能“安全增量”，交给全量路径。
        assert!(plan_incremental_append(&[], &items[..1]).is_none());
        assert!(plan_incremental_append(&items[..1], &items[..0]).is_none());
        // 不可成组的同类单条不合并：旧项全部保留，只追加新项。
        let links = [test_kind_item(1, "link"), test_kind_item(2, "link")];
        let plan = plan_incremental_append(&links[..1], &links[1..]).unwrap();
        assert_eq!(plan.from, 1);
        assert!(!plan.continues_text_run);
    }

    /// 根 items 只承载 .length：轻量模型报告行数，不构造/返回任何全量 ItemView 行。
    #[test]
    fn root_items_count_model_is_length_only() {
        let model = item_count_model(1234);
        assert_eq!(model.row_count(), 1234);
        assert!(model.row_data(0).is_none());
        assert_eq!(item_count_model(0).row_count(), 0);
    }
    /// P4 修复：内容变短/滚动越界时，纯夹紧 helper 必须把偏移收回合法区间并报告回写。
    #[test]
    fn main_scroll_clamp_stays_inside_content_bounds() {
        assert_eq!(clamp_main_scroll_y(300.0, 2000.0, 600.0), (300.0, false));
        assert_eq!(clamp_main_scroll_y(1400.0, 2000.0, 600.0), (1400.0, false));
        assert_eq!(clamp_main_scroll_y(1800.0, 1200.0, 600.0), (600.0, true));
        assert_eq!(clamp_main_scroll_y(-30.0, 2000.0, 600.0), (0.0, true));
        assert_eq!(clamp_main_scroll_y(250.0, 500.0, 600.0), (0.0, true));
        assert_eq!(clamp_main_scroll_y(0.0, 500.0, 600.0), (0.0, false));
        assert_eq!(clamp_main_scroll_y(0.0, 600.0, 600.0), (0.0, false));
        assert_eq!(clamp_main_scroll_y(f32::NAN, 600.0, 600.0), (0.0, true));
        assert_eq!(clamp_main_scroll_y(10.0, f32::NAN, 600.0), (0.0, true));
    }

    /// P4 修复：筛选/搜索/删除使内容变短后，旧深滚动值未经 clamp 会选到空窗口；
    /// clamp 后同一旧值必须落到最后一段非空窗口（start < total 且 end > start）。
    #[test]
    fn clamped_scroll_never_produces_empty_tail_window() {
        let multi = HashSet::new();
        let big: Vec<ClipItem> = (1..=30).map(|id| test_kind_item(id, "link")).collect();
        let big_layout = full_test_layout(&big, &multi);
        let vh = 600.0f32;
        let stale_y = (big_layout.height - vh).max(0.0);
        assert!(stale_y > 0.0);

        let small: Vec<ClipItem> = (1..=5).map(|id| test_kind_item(id, "link")).collect();
        let small_layout = full_test_layout(&small, &multi);
        assert!(small_layout.height < big_layout.height);
        let (raw_start, raw_end) = window_group_range(&small_layout.groups, stale_y, vh, 64.0);
        assert_eq!(
            (raw_start, raw_end),
            (small_layout.groups.len(), small_layout.groups.len()),
            "不 clamp 时旧深滚动值会得到 start == end == total 的空窗口"
        );
        let (y, wrote) = clamp_main_scroll_y(stale_y, small_layout.height, vh);
        assert!(wrote);
        let (start, end) = window_group_range(&small_layout.groups, y, vh, 64.0);
        assert!(start < small_layout.groups.len());
        assert!(end > start);
        assert_eq!(end, small_layout.groups.len());

        // 内容仍高于视口、但比旧内容短：同样要夹到新的最大偏移而不是空窗口。
        let medium: Vec<ClipItem> = (1..=20).map(|id| test_kind_item(id, "link")).collect();
        let medium_layout = full_test_layout(&medium, &multi);
        assert!(medium_layout.height > vh && medium_layout.height < big_layout.height);
        let (y, wrote) = clamp_main_scroll_y(stale_y, medium_layout.height, vh);
        assert!(wrote);
        let (start, end) = window_group_range(&medium_layout.groups, y, vh, 64.0);
        assert!(start < medium_layout.groups.len());
        assert!(end > start);
        assert_eq!(end, medium_layout.groups.len());
    }

    /// P4 增量编排：只有旧窗口覆盖到被重建的 suffix 才需要强制重发。
    #[test]
    fn incremental_append_only_resends_window_when_it_touches_rebuilt_suffix() {
        assert!(!window_needs_resend(0, 0));
        assert!(!window_needs_resend(4, 4));
        assert!(!window_needs_resend(2, 4));
        assert!(window_needs_resend(5, 4));
        assert!(window_needs_resend(1, 0));
    }

    /// P4 增量编排：前缀 file 行的 image_thumb 占位与缓存不一致时必须回退全量。
    #[test]
    fn prefix_layout_drift_detects_file_thumbnail_placeholder_mismatch() {
        let mut file_view = test_view(7, false, false);
        file_view.kind = "file".into();
        file_view.is_file = true;
        file_view.image_thumb = false;
        let other = test_view(8, false, false); // image_thumb=true 但 kind=text，不参与校验
        let group = ItemGroupView {
            kind: "single".into(),
            height: 86.0,
            cols: 1,
            card_width: 108.0,
            items: ModelRc::new(VecModel::from(vec![file_view.clone(), other])),
            gap_top: 0.0,
            gap_bottom: 8.0,
            round_top: true,
            round_bottom: true,
            offset_y: 0.0,
        };
        let groups = vec![group];
        assert!(!prefix_layout_drift(&groups, 0, |_| true), "cut 之外不检查");
        assert!(
            !prefix_layout_drift(&groups, 1, |_| false),
            "file 占位 false 与缓存 miss 一致"
        );
        assert!(
            prefix_layout_drift(&groups, 1, |_| true),
            "缓存命中而前缀占位 false：需回退全量"
        );

        let mut cached_view = file_view;
        cached_view.image_thumb = true;
        let cached_group = ItemGroupView {
            kind: "single".into(),
            height: 138.0,
            cols: 1,
            card_width: 108.0,
            items: ModelRc::new(VecModel::from(vec![cached_view])),
            gap_top: 0.0,
            gap_bottom: 8.0,
            round_top: true,
            round_bottom: true,
            offset_y: 0.0,
        };
        let cached_groups = [cached_group];
        assert!(!prefix_layout_drift(&cached_groups, 1, |_| true));
        assert!(
            prefix_layout_drift(&cached_groups, 1, |_| false),
            "缓存被淘汰而占位 true：需回退全量"
        );
    }

    /// P4 修复：入场动画只随首屏窗口快照发送一次；之后重发窗口不再重放淡入。
    #[test]
    fn enter_anim_is_sent_only_with_the_initial_window() {
        let mut first = test_view(1, false, false);
        first.enter_anim = true;
        first.enter_delay = 18;
        let mut second = test_view(2, false, false);
        second.enter_anim = true;
        second.enter_delay = 36;
        let group = ItemGroupView {
            kind: "single".into(),
            height: 86.0,
            cols: 1,
            card_width: 108.0,
            items: ModelRc::new(VecModel::from(vec![first, second])),
            gap_top: 8.0,
            gap_bottom: 8.0,
            round_top: true,
            round_bottom: true,
            offset_y: 0.0,
        };
        let mut canonical = vec![group];
        // 首屏窗口是 canonical 先克隆再 set_groups 的：克隆里 enter_anim 仍为
        // true，首次淡入照常播放。
        let initial_payload = canonical[0].items.row_data(0).unwrap();
        assert!(initial_payload.enter_anim);
        assert_eq!(initial_payload.enter_delay, 18);
        assert!(clear_enter_anim(&mut canonical));
        for k in 0..2 {
            let it = canonical[0].items.row_data(k).unwrap();
            assert!(!it.enter_anim);
            assert_eq!(it.enter_delay, 0);
        }
        // 之后滚动/局部刷新/分页重发窗口时，克隆到的视图不再播放淡入。
        assert!(!canonical[0].items.row_data(0).unwrap().enter_anim);
        // 幂等：再次清理不重建模型，也不报告变化。
        let model = canonical[0].items.clone();
        assert!(!clear_enter_anim(&mut canonical));
        assert_eq!(canonical[0].items, model);
    }

    /// P4 修复：增量预解码候选只来自 suffix 的 file 行，且跳过已缓存/已失败。
    #[test]
    fn incremental_preload_candidates_are_suffix_only_image_files() {
        let mut file = test_kind_item(1, "file");
        file.preview = "a.png".into();
        let mut cached_file = test_kind_item(2, "file");
        cached_file.preview = "b.png".into();
        let mut failed_file = test_kind_item(3, "file");
        failed_file.preview = "c.png".into();
        let text = test_kind_item(4, "text");
        let suffix = vec![file, cached_file, failed_file, text];
        let cached = |id: i64| id == 2;
        let failed: HashSet<i64> = [3i64].into_iter().collect();
        let candidates = incremental_thumb_candidates(&suffix, cached, &failed);
        assert_eq!(candidates, vec![(1, "a.png")]);
    }
}
