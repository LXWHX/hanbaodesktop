use crate::registry::{BoxModuleFuture, Module, ModuleContext};
use base64::Engine as _;
use hanbao_core::{
    ClipboardEntryDto, ClipboardShelfPayload, ModuleCategory, ModuleManifest, ShelfEntryDto,
};
use hanbao_storage::HistoryDb;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassExW, TranslateMessage, UnregisterClassW, HWND_MESSAGE, MSG,
    WINDOW_EX_STYLE, WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WNDCLASSEXW, WS_OVERLAPPED,
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const MAX_TEXT_CHARS: usize = 20_000;
const MAX_UNPINNED: usize = 30;
const MAX_IMAGE_DIM: u32 = 4096;

pub struct ClipboardShelfModule {
    search_query: Arc<Mutex<String>>,
}

impl ClipboardShelfModule {
    pub fn new() -> Self {
        Self {
            search_query: Arc::new(Mutex::new(String::new())),
        }
    }

    pub fn set_search_query(&self, ctx: &ModuleContext, query: String) {
        if let Ok(mut g) = self.search_query.lock() {
            *g = query;
        }
        self.emit_snapshot(ctx);
    }

    pub fn emit_snapshot(&self, ctx: &ModuleContext) {
        let query = self.search_query.lock().map(|g| g.clone()).unwrap_or_default();
        if let Some(db) = ctx.history_db.as_ref() {
            let payload = build_payload(db, &query);
            if let Ok(json) = serde_json::to_value(&payload) {
                ctx.emit_data("clipboard-shelf", json);
            }
        }
    }

    pub fn copy_clip_item(&self, ctx: &ModuleContext, id: i64) -> Result<(), String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        let item = db
            .get_clipboard_item(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clipboard item not found".to_string())?;
        if item.kind == "image" {
            let path = item
                .image_path
                .as_deref()
                .ok_or_else(|| "missing image path".to_string())?;
            write_png_to_clipboard(Path::new(path))?;
        } else if let Some(text) = item.text_content.as_deref() {
            write_text_to_clipboard(text)?;
        }
        ctx.trigger_transient_mood_with_cd("clip_send", "sending", 3);
        Ok(())
    }

    pub fn toggle_pin(&self, ctx: &ModuleContext, id: i64) -> Result<bool, String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        let pinned = db.toggle_clipboard_pin(id).map_err(|e| e.to_string())?;
        self.emit_snapshot(ctx);
        Ok(pinned)
    }

    pub fn delete_clip(&self, ctx: &ModuleContext, id: i64) -> Result<(), String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        db.delete_clipboard_item(id).map_err(|e| e.to_string())?;
        self.emit_snapshot(ctx);
        Ok(())
    }

    pub fn clear_recent(&self, ctx: &ModuleContext) -> Result<(), String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        db.clear_unpinned_clipboard().map_err(|e| e.to_string())?;
        self.emit_snapshot(ctx);
        Ok(())
    }

    pub fn ocr_clip_item(
        &self,
        ctx: &ModuleContext,
        id: i64,
    ) -> Result<crate::shelf_tools::ShelfSmartResult, String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        let item = db
            .get_clipboard_item(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "clipboard item not found".to_string())?;
        if item.kind != "image" {
            return Err("仅支持对剪贴板图片执行 OCR 识别".to_string());
        }
        let path = item
            .image_path
            .as_deref()
            .ok_or_else(|| "图片文件不存在".to_string())?;
        let result = crate::shelf_tools::ocr_image_file(Path::new(path))?;
        write_text_to_clipboard(&result.text)?;
        ctx.trigger_transient_mood_with_cd("clip_ocr", "proud", 5);
        Ok(result)
    }

    pub fn add_shelf_paths(&self, ctx: &ModuleContext, paths: Vec<String>) -> Result<(), String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        let ts = now_ms() as i64;
        let mut added = false;
        for raw in paths {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let p = PathBuf::from(trimmed);
            let meta = std::fs::metadata(&p).ok();
            let is_dir = meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let name = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(trimmed)
                .to_string();
            db.upsert_shelf_item(trimmed, &name, is_dir, size_bytes, ts)
                .map_err(|e| e.to_string())?;
            added = true;
        }
        self.emit_snapshot(ctx);
        if added {
            ctx.trigger_transient_mood("receiving");
            ctx.trigger_pet_action("munch", None, None);
        }
        Ok(())
    }

    pub fn reorder_shelf(&self, ctx: &ModuleContext, ordered_ids: Vec<i64>) -> Result<(), String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        db.reorder_shelf_items(&ordered_ids)
            .map_err(|e| e.to_string())?;
        self.emit_snapshot(ctx);
        Ok(())
    }

    pub fn remove_shelf_item(&self, ctx: &ModuleContext, id: i64) -> Result<(), String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        db.remove_shelf_item(id).map_err(|e| e.to_string())?;
        self.emit_snapshot(ctx);
        Ok(())
    }

    pub fn clear_shelf(&self, ctx: &ModuleContext) -> Result<(), String> {
        let db = ctx
            .history_db
            .as_ref()
            .ok_or_else(|| "history database unavailable".to_string())?;
        db.clear_shelf_items().map_err(|e| e.to_string())?;
        self.emit_snapshot(ctx);
        Ok(())
    }
}

impl Default for ClipboardShelfModule {
    fn default() -> Self {
        Self::new()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:016x}", hash)
}

fn make_preview(text: &str) -> String {
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (i, ch) in collapsed.chars().enumerate() {
        if i >= 110 {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn build_payload(db: &HistoryDb, query: &str) -> ClipboardShelfPayload {
    let clips_raw = db.list_clipboard_items(query, 40).unwrap_or_default();
    let clips = clips_raw
        .into_iter()
        .map(|r| {
            let image_data_url = r.image_path.as_deref().and_then(|p| {
                let bytes = std::fs::read(p).ok()?;
                if bytes.len() > 2 * 1024 * 1024 {
                    return None;
                }
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                Some(format!("data:image/png;base64,{}", b64))
            });
            ClipboardEntryDto {
                id: r.id,
                kind: r.kind,
                preview: r.preview,
                text_content: r.text_content,
                image_data_url,
                pinned: r.pinned,
                updated_at_ms: r.updated_at_ms,
            }
        })
        .collect();

    let shelf = db
        .list_shelf_items(30)
        .unwrap_or_default()
        .into_iter()
        .map(|s| ShelfEntryDto {
            id: s.id,
            path: s.path,
            name: s.name,
            is_dir: s.is_dir,
            size_bytes: s.size_bytes,
            added_at_ms: s.added_at_ms,
        })
        .collect();

    ClipboardShelfPayload {
        clips,
        shelf,
        search_query: query.to_string(),
        updated_at_ms: now_ms(),
    }
}

struct ClipboardGuard;
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn open_clipboard_retry() -> Option<ClipboardGuard> {
    for _ in 0..5 {
        if unsafe { OpenClipboard(HWND::default()) }.is_ok() {
            return Some(ClipboardGuard);
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    None
}

unsafe fn should_exclude_clipboard() -> bool {
    let fmt_exclude =
        RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
    if fmt_exclude != 0 && IsClipboardFormatAvailable(fmt_exclude).is_ok() {
        return true;
    }
    let fmt_history = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
    if fmt_history != 0 && IsClipboardFormatAvailable(fmt_history).is_ok() {
        if let Ok(handle) = GetClipboardData(fmt_history) {
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal);
            if !ptr.is_null() {
                let val = *(ptr as *const u32);
                let _ = GlobalUnlock(hglobal);
                if val == 0 {
                    return true;
                }
            }
        }
    }
    false
}

fn read_clipboard_text_and_dib() -> (Option<String>, Option<Vec<u8>>) {
    let Some(_guard) = open_clipboard_retry() else {
        return (None, None);
    };
    unsafe {
        if should_exclude_clipboard() {
            return (None, None);
        }

        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok() {
            if let Ok(handle) = GetClipboardData(CF_UNICODETEXT) {
                let hglobal = HGLOBAL(handle.0);
                let size = GlobalSize(hglobal);
                let ptr = GlobalLock(hglobal);
                if !ptr.is_null() && size >= 2 {
                    let u16_slice = std::slice::from_raw_parts(ptr as *const u16, size / 2);
                    let nul = u16_slice.iter().position(|&c| c == 0).unwrap_or(u16_slice.len());
                    let text = String::from_utf16_lossy(&u16_slice[..nul]);
                    let _ = GlobalUnlock(hglobal);
                    if !text.trim().is_empty() && text.chars().count() <= MAX_TEXT_CHARS {
                        return (Some(text), None);
                    }
                } else if !ptr.is_null() {
                    let _ = GlobalUnlock(hglobal);
                }
            }
        }

        if IsClipboardFormatAvailable(CF_DIB).is_ok() {
            if let Ok(handle) = GetClipboardData(CF_DIB) {
                let hglobal = HGLOBAL(handle.0);
                let size = GlobalSize(hglobal);
                let ptr = GlobalLock(hglobal);
                if !ptr.is_null() && size > std::mem::size_of::<BITMAPINFOHEADER>() && size <= 32 * 1024 * 1024 {
                    let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
                    let _ = GlobalUnlock(hglobal);
                    return (None, Some(bytes));
                } else if !ptr.is_null() {
                    let _ = GlobalUnlock(hglobal);
                }
            }
        }
    }
    (None, None)
}

fn encode_dib_to_png(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if dib.len() < std::mem::size_of::<BITMAPINFOHEADER>() {
        return None;
    }
    let header: BITMAPINFOHEADER =
        unsafe { std::ptr::read_unaligned(dib.as_ptr() as *const BITMAPINFOHEADER) };
    let header_size = header.biSize as usize;
    if header_size < std::mem::size_of::<BITMAPINFOHEADER>() || dib.len() <= header_size {
        return None;
    }
    let width = u32::try_from(header.biWidth).ok()?;
    let top_down = header.biHeight < 0;
    let height = header.biHeight.unsigned_abs();
    if width == 0 || height == 0 || width > MAX_IMAGE_DIM || height > MAX_IMAGE_DIM {
        return None;
    }
    let bpp = header.biBitCount;
    if bpp != 24 && bpp != 32 {
        return None;
    }
    // BI_RGB = 0, BI_BITFIELDS = 3 (extra 12-byte color masks before pixels)
    let mask_bytes = if header.biCompression == 3 && header_size == 40 {
        12
    } else {
        0
    };
    let pixel_offset = header_size + mask_bytes;
    if dib.len() <= pixel_offset {
        return None;
    }
    let pixels = &dib[pixel_offset..];
    let stride = (((width as usize) * (bpp as usize) + 31) / 32) * 4;
    if pixels.len() < stride * (height as usize) {
        return None;
    }

    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height as usize {
        let src_y = if top_down { y } else { (height as usize) - 1 - y };
        let row = &pixels[src_y * stride..src_y * stride + (width as usize) * ((bpp / 8) as usize)];
        for x in 0..width as usize {
            let dst = (y * (width as usize) + x) * 4;
            if bpp == 32 {
                let s = x * 4;
                rgba[dst] = row[s + 2];
                rgba[dst + 1] = row[s + 1];
                rgba[dst + 2] = row[s];
                rgba[dst + 3] = if row[s + 3] == 0 { 255 } else { row[s + 3] };
            } else {
                let s = x * 3;
                rgba[dst] = row[s + 2];
                rgba[dst + 1] = row[s + 1];
                rgba[dst + 2] = row[s];
                rgba[dst + 3] = 255;
            }
        }
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&rgba).ok()?;
    }
    Some((width, height, png_bytes))
}

pub fn write_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    wide.push(0);
    let bytes = wide.len() * std::mem::size_of::<u16>();

    let _guard = open_clipboard_retry().ok_or_else(|| "无法打开剪贴板".to_string())?;
    unsafe {
        EmptyClipboard().map_err(|e| format!("EmptyClipboard: {e}"))?;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| format!("GlobalAlloc: {e}"))?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return Err("GlobalLock failed".to_string());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
        let _ = GlobalUnlock(hmem);
        SetClipboardData(CF_UNICODETEXT, windows::Win32::Foundation::HANDLE(hmem.0))
            .map_err(|e| format!("SetClipboardData: {e}"))?;
    }
    Ok(())
}

pub fn write_png_to_clipboard(path: &Path) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let width = info.width;
    let height = info.height;
    let bytes = &buf[..info.buffer_size()];

    let mut dib = Vec::with_capacity(
        std::mem::size_of::<BITMAPINFOHEADER>() + (width as usize) * (height as usize) * 4,
    );
    let hdr = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32), // top-down DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: 0,
        biSizeImage: width * height * 4,
        ..Default::default()
    };
    let hdr_bytes = unsafe {
        std::slice::from_raw_parts(
            (&hdr as *const BITMAPINFOHEADER) as *const u8,
            std::mem::size_of::<BITMAPINFOHEADER>(),
        )
    };
    dib.extend_from_slice(hdr_bytes);

    let step = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return Err("unsupported PNG color type".to_string()),
    };
    for px in bytes.chunks_exact(step) {
        dib.push(px[2]);
        dib.push(px[1]);
        dib.push(px[0]);
        dib.push(if step == 4 { px[3] } else { 255 });
    }

    let _guard = open_clipboard_retry().ok_or_else(|| "无法打开剪贴板".to_string())?;
    unsafe {
        EmptyClipboard().map_err(|e| format!("EmptyClipboard: {e}"))?;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, dib.len()).map_err(|e| format!("GlobalAlloc: {e}"))?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            return Err("GlobalLock failed".to_string());
        }
        std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr as *mut u8, dib.len());
        let _ = GlobalUnlock(hmem);
        SetClipboardData(CF_DIB, windows::Win32::Foundation::HANDLE(hmem.0))
            .map_err(|e| format!("SetClipboardData: {e}"))?;
    }
    Ok(())
}

struct ListenerState {
    ctx: Arc<ModuleContext>,
    search_query: Arc<Mutex<String>>,
    clips_dir: PathBuf,
}

unsafe extern "system" fn clipboard_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLIPBOARDUPDATE => {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ) as *const ListenerState;
            if !ptr.is_null() {
                let state = &*ptr;
                handle_clipboard_change(state);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = RemoveClipboardFormatListener(hwnd);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn handle_clipboard_change(state: &ListenerState) {
    let Some(db) = state.ctx.history_db.as_ref() else {
        return;
    };
    let (text_opt, dib_opt) = read_clipboard_text_and_dib();
    let ts = now_ms() as i64;
    let mut updated = false;

    if let Some(text) = text_opt {
        if crate::shelf_tools::is_sensitive_clipboard_text(&text) {
            debug!("skipped sensitive clipboard text");
            return;
        }
        let hash = fnv1a_hex(text.as_bytes());
        let preview = make_preview(&text);
        if db
            .upsert_clipboard_item("text", Some(&text), None, &preview, &hash, ts, MAX_UNPINNED)
            .is_ok()
        {
            updated = true;
        }
    } else if let Some(dib) = dib_opt {
        if let Some((w, h, png_bytes)) = encode_dib_to_png(&dib) {
            let hash = fnv1a_hex(&png_bytes);
            let _ = std::fs::create_dir_all(&state.clips_dir);
            let img_path = state.clips_dir.join(format!("clip_{}.png", hash));
            if std::fs::write(&img_path, &png_bytes).is_ok() {
                let preview = format!("图片 {}×{} ({:.1} KB)", w, h, png_bytes.len() as f64 / 1024.0);
                let img_str = img_path.to_string_lossy().to_string();
                if db
                    .upsert_clipboard_item(
                        "image",
                        None,
                        Some(&img_str),
                        &preview,
                        &hash,
                        ts,
                        MAX_UNPINNED,
                    )
                    .is_ok()
                {
                    updated = true;
                }
            }
        }
    }

    if updated {
        let query = state
            .search_query
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let payload = build_payload(db, &query);
        debug!("clipboard updated: {} clips", payload.clips.len());
        if let Ok(json) = serde_json::to_value(&payload) {
            state.ctx.emit_data("clipboard-shelf", json);
        }
        state
            .ctx
            .trigger_pet_action_with_cd("clip_copy", "emote", Some("sparkle"), None, 15);
    }
}

impl Module for ClipboardShelfModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            id: "clipboard-shelf".to_string(),
            name: "剪贴板与暂存架".to_string(),
            description: "事件监听文本/图片剪贴板历史（支持搜索/置顶/SQLite持久化）与文件暂存架".to_string(),
            category: ModuleCategory::Productivity,
            icon: "clipboard".to_string(),
            default_enabled: false,
            requires_permissions: vec![],
            phase: "Phase 1".to_string(),
            coming_soon: false,
            overhead_hint: "事件驱动 · 零轮询".to_string(),
        }
    }

    fn start(
        &self,
        _settings: serde_json::Value,
        ctx: Arc<ModuleContext>,
        cancel: CancellationToken,
    ) -> BoxModuleFuture {
        let search_query = self.search_query.clone();

        Box::pin(async move {
            let clips_dir = ctx
                .storage
                .as_ref()
                .map(|s| s.clips_dir())
                .unwrap_or_else(|| std::env::temp_dir().join("hanbao_clips"));

            if let Some(db) = ctx.history_db.as_ref() {
                let q = search_query.lock().map(|g| g.clone()).unwrap_or_default();
                let payload = build_payload(db, &q);
                if let Ok(json) = serde_json::to_value(&payload) {
                    ctx.emit_data("clipboard-shelf", json);
                }
            }

            let hwnd_slot = Arc::new(AtomicIsize::new(0));
            let hwnd_for_thread = hwnd_slot.clone();
            let state = Box::new(ListenerState {
                ctx: ctx.clone(),
                search_query: search_query.clone(),
                clips_dir,
            });
            let state_addr = Box::into_raw(state) as usize;

            let join = std::thread::Builder::new()
                .name("hanbao-clipboard".into())
                .spawn(move || unsafe {
                    let hinstance = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
                    let class_name = w!("HanbaoClipboardListenerClass");
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(clipboard_wnd_proc),
                        hInstance: hinstance.into(),
                        lpszClassName: class_name,
                        ..Default::default()
                    };
                    let _ = RegisterClassExW(&wc);
                    let hwnd = CreateWindowExW(
                        WINDOW_EX_STYLE(0),
                        class_name,
                        w!("HanbaoClipboard"),
                        WS_OVERLAPPED,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        None,
                        hinstance,
                        None,
                    );
                    if let Ok(hwnd) = hwnd {
                        windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                            hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                            state_addr as isize,
                        );
                        hwnd_for_thread.store(hwnd.0 as isize, Ordering::SeqCst);
                        if let Err(err) = AddClipboardFormatListener(hwnd) {
                            warn!("AddClipboardFormatListener failed: {}", err);
                        }
                        let mut msg = MSG::default();
                        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        let _ = RemoveClipboardFormatListener(hwnd);
                    }
                    let _ = UnregisterClassW(class_name, hinstance);
                    drop(Box::from_raw(state_addr as *mut ListenerState));
                });

            info!("clipboard-shelf module started (event-driven)");
            cancel.cancelled().await;
            let raw_hwnd = hwnd_slot.load(Ordering::SeqCst);
            if raw_hwnd != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(raw_hwnd as *mut core::ffi::c_void),
                        WM_CLOSE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            if let Ok(handle) = join {
                let _ = tokio::task::spawn_blocking(move || {
                    let _ = handle.join();
                })
                .await;
            }
            info!("clipboard-shelf module stopped");
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_32bit_top_down_dib_to_valid_png() {
        let width = 2i32;
        let height = -2i32;
        let hdr = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: 16,
            ..Default::default()
        };
        let mut dib = Vec::new();
        let hdr_bytes = unsafe {
            std::slice::from_raw_parts(
                (&hdr as *const BITMAPINFOHEADER) as *const u8,
                std::mem::size_of::<BITMAPINFOHEADER>(),
            )
        };
        dib.extend_from_slice(hdr_bytes);
        // 4 BGRA pixels
        dib.extend_from_slice(&[
            10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
        ]);

        let (w, h, png_bytes) = encode_dib_to_png(&dib).expect("png encoded");
        assert_eq!((w, h), (2, 2));
        assert!(png_bytes.starts_with(b"\x89PNG"));
    }
}
