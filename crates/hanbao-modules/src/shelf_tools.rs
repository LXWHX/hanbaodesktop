use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Foundation::{PropertyType, PropertyValue};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat,
    BitmapPropertySet, BitmapTransform, BitmapTypedValue, ExifOrientationMode,
    ColorManagementMode,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
use windows::Storage::{FileAccessMode, StorageFile};
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

const MAX_OCR_FILE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_OCR_CHARS: usize = 32 * 1024;
const PDF_SAMPLE_PAGES: u32 = 6;
const MAX_JOIN_PIXELS: u64 = 24_000_000;
const MAX_JOIN_HEIGHT: u32 = 32_768;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShelfSmartResult {
    pub kind: String,
    pub text: String,
    pub lines: Vec<String>,
    pub pages: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfToolOp {
    Zip,
    Compress,
    Half,
    Join,
}

struct ComGuard(bool);
impl ComGuard {
    fn init() -> Result<Self, String> {
        match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            Ok(()) => Ok(Self(true)),
            Err(err) if err.code() == RPC_E_CHANGED_MODE => Ok(Self(false)),
            Err(err) => Err(format!("WinRT 初始化失败: {err}")),
        }
    }
}
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                RoUninitialize();
            }
        }
    }
}

/// Filters common API tokens, private keys, and credentials before saving clipboard text.
pub fn is_sensitive_clipboard_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains("-----BEGIN ") && trimmed.contains("PRIVATE KEY-----") {
        return true;
    }
    if trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    if trimmed.len() >= 20 {
        for prefix in [
            "sk-",
            "sk-proj-",
            "sk-ant-",
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "github_pat_",
        ] {
            if trimmed.starts_with(prefix) {
                return true;
            }
        }
    }
    if trimmed.len() == 20
        && trimmed.starts_with("AKIA")
        && trimmed[4..]
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return true;
    }
    false
}

fn normalize_ocr_spacing(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut line_out = String::new();
        let mut prev_ascii_alnum = false;
        for part in line.split_whitespace() {
            let first_ascii_alnum = part
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric());
            if prev_ascii_alnum && first_ascii_alnum {
                line_out.push(' ');
            }
            prev_ascii_alnum = part
                .chars()
                .last()
                .is_some_and(|c| c.is_ascii_alphanumeric());
            line_out.push_str(part);
        }
        let trimmed = line_out.trim();
        if !trimmed.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(trimmed);
        }
    }
    out
}

pub fn abstract_lines(text: &str) -> Vec<String> {
    let normalized = normalize_ocr_spacing(text).replace(". ", ".\n");
    let keywords = [
        "摘要",
        "结论",
        "结果",
        "建议",
        "因此",
        "预计",
        "关键",
        "summary",
        "conclusion",
        "result",
    ];
    let mut sentences: Vec<(usize, String, usize)> = Vec::new();
    let mut cur = String::new();
    let mut idx = 0usize;
    for ch in normalized.chars() {
        cur.push(ch);
        if matches!(ch, '。' | '！' | '？' | '!' | '?' | '\n') {
            let s = cur.trim();
            if s.chars().count() >= 8 {
                let lower = s.to_lowercase();
                let kw_score = keywords.iter().filter(|w| lower.contains(*w)).count() * 5;
                let digit_score = usize::from(s.chars().any(|c| c.is_ascii_digit()));
                sentences.push((idx, s.to_string(), kw_score + digit_score));
                idx += 1;
            }
            cur.clear();
        }
    }
    let tail = cur.trim();
    if tail.chars().count() >= 8 {
        let lower = tail.to_lowercase();
        let kw_score = keywords.iter().filter(|w| lower.contains(*w)).count() * 5;
        let digit_score = usize::from(tail.chars().any(|c| c.is_ascii_digit()));
        sentences.push((idx, tail.to_string(), kw_score + digit_score));
    }

    sentences.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let mut best: Vec<(usize, String)> = Vec::new();
    for (i, s, _) in sentences {
        if !best.iter().any(|(_, prev)| prev == &s) {
            best.push((i, s));
        }
        if best.len() == 3 {
            break;
        }
    }
    best.sort_by_key(|p| p.0);
    best.into_iter()
        .map(|(_, s)| s.chars().take(320).collect())
        .collect()
}

fn ocr_decoder(engine: &OcrEngine, decoder: &BitmapDecoder) -> Result<String, String> {
    let max_dim = OcrEngine::MaxImageDimension()
        .map_err(|e| format!("无法获取 OCR 最大尺寸: {e}"))?
        .min(4096);
    let w = decoder.PixelWidth().map_err(|e| e.to_string())?;
    let h = decoder.PixelHeight().map_err(|e| e.to_string())?;
    if w == 0 || h == 0 || w > max_dim || h > max_dim {
        return Err(format!("图片尺寸 ({w}×{h}) 超出 OCR 限制 ({max_dim}px)"));
    }
    let bitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("解码位图失败: {e}"))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("OCR 识别失败: {e}"))?;
    let lines = result.Lines().map_err(|e| e.to_string())?;
    let count = lines.Size().map_err(|e| e.to_string())?;
    let mut out = String::new();
    for i in 0..count {
        let line = lines
            .GetAt(i)
            .and_then(|l| l.Text())
            .map_err(|e| e.to_string())?
            .to_string_lossy();
        out.push_str(&line);
        out.push('\n');
        if out.len() >= MAX_OCR_CHARS {
            break;
        }
    }
    Ok(out)
}

fn validate_ocr_input(path: &Path) -> Result<PathBuf, String> {
    let meta = fs::metadata(path).map_err(|_| "文件不存在或无法访问".to_string())?;
    if !meta.is_file() {
        return Err("仅支持识别单个文件".to_string());
    }
    if meta.len() > MAX_OCR_FILE_BYTES {
        return Err("文件超过 64 MB 限制".to_string());
    }
    std::path::absolute(path).map_err(|e| format!("无法解析绝对路径: {e}"))
}

pub fn ocr_image_file(path: &Path) -> Result<ShelfSmartResult, String> {
    let abs = validate_ocr_input(path)?;
    let _com = ComGuard::init()?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Windows 未安装可用的 OCR 语言包".to_string())?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(abs.as_os_str()))
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("打开图片失败: {e}"))?;
    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("不支持的图片格式: {e}"))?;
    let raw = ocr_decoder(&engine, &decoder)?;
    let text = normalize_ocr_spacing(&raw);
    if text.is_empty() {
        return Err("未在图片中识别到文字".to_string());
    }
    let lines = text.lines().map(|s| s.to_string()).collect();
    Ok(ShelfSmartResult {
        kind: "ocr".to_string(),
        text,
        lines,
        pages: None,
    })
}

pub fn summarize_pdf_file(path: &Path) -> Result<ShelfSmartResult, String> {
    let abs = validate_ocr_input(path)?;
    let _com = ComGuard::init()?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| "Windows 未安装可用的 OCR 语言包".to_string())?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(abs.as_os_str()))
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("打开 PDF 失败: {e}"))?;
    let doc = PdfDocument::LoadFromFileAsync(&file)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("无法加载 PDF 文档: {e}"))?;
    let pages = doc.PageCount().map_err(|e| e.to_string())?;
    if pages == 0 {
        return Err("PDF 页面为空".to_string());
    }

    let sample_count = pages.min(PDF_SAMPLE_PAGES);
    let mut full_text = String::new();
    for i in 0..sample_count {
        let index = if pages <= PDF_SAMPLE_PAGES {
            i
        } else {
            i * (pages - 1) / (PDF_SAMPLE_PAGES - 1)
        };
        let page = doc.GetPage(index).map_err(|e| e.to_string())?;
        let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
        let opts = PdfPageRenderOptions::new().map_err(|e| e.to_string())?;
        let size = page.Size().map_err(|e| e.to_string())?;
        let max_side = size.Width.max(size.Height).max(1.0);
        let ratio = 1800.0 / max_side;
        opts.SetDestinationWidth(((size.Width * ratio) as u32).max(1))
            .map_err(|e| e.to_string())?;
        opts.SetDestinationHeight(((size.Height * ratio) as u32).max(1))
            .map_err(|e| e.to_string())?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts)
            .map_err(|e| e.to_string())?
            .get()
            .map_err(|e| e.to_string())?;
        let _ = page.Close();
        stream.Seek(0).map_err(|e| e.to_string())?;
        let decoder = BitmapDecoder::CreateAsync(&stream)
            .map_err(|e| e.to_string())?
            .get()
            .map_err(|e| e.to_string())?;
        full_text.push_str(&ocr_decoder(&engine, &decoder)?);
        full_text.push('\n');
    }

    let lines = abstract_lines(&full_text);
    if lines.is_empty() {
        return Err("未能从 PDF 中提取有效文本摘要".to_string());
    }
    let text = lines.join("\n");
    Ok(ShelfSmartResult {
        kind: "pdf_summary".to_string(),
        text,
        lines,
        pages: Some(pages),
    })
}

pub fn smart_read_file(path: &Path) -> Result<ShelfSmartResult, String> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "pdf" {
        summarize_pdf_file(path)
    } else if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "heic"
    ) {
        ocr_image_file(path)
    } else {
        Err("暂不支持该文件类型的智能识别（支持图片与 PDF）".to_string())
    }
}

fn export_dir() -> Result<PathBuf, String> {
    let wide = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }
        .map_err(|e| format!("无法获取下载目录: {e}"))?;
    let path_str = unsafe { wide.to_string() };
    unsafe { CoTaskMemFree(Some(wide.0.cast())) };
    let base = path_str.map_err(|e| format!("路径转换失败: {e}"))?;
    Ok(PathBuf::from(base).join("汉堡导出"))
}

pub fn numbered_filename(name: &str, n: usize) -> String {
    if n <= 1 {
        return name.to_string();
    }
    let path = Path::new(name);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let suffix = &name[stem.len()..];
    format!("{stem} ({n}){suffix}")
}

fn create_unique_export_path(dir: &Path, desired_name: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("创建导出目录失败: {e}"))?;
    for n in 1..10_000 {
        let candidate = dir.join(numbered_filename(desired_name, n));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("导出文件重名次数过多".to_string())
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn write_zip_archive(files: &[PathBuf], out: &mut impl Write) -> io::Result<()> {
    struct Entry {
        name_bytes: Vec<u8>,
        crc: u32,
        size: u32,
        offset: u32,
    }
    let mut entries = Vec::with_capacity(files.len());
    let mut used_names = HashSet::new();
    let mut offset: u64 = 0;

    for path in files {
        let mut f = File::open(path)?;
        let meta_len = f.metadata()?.len();
        if meta_len > u32::MAX as u64 {
            return Err(io::Error::other("暂不支持超过 4GB 的单文件打包"));
        }
        let mut buf = Vec::with_capacity(meta_len as usize);
        f.read_to_end(&mut buf)?;
        let size = buf.len() as u32;
        let crc = crc32(&buf);

        let base = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "file.bin".to_string());
        let unique_name = (1..)
            .map(|i| numbered_filename(&base, i))
            .find(|cand| used_names.insert(cand.to_lowercase()))
            .unwrap();
        let name_bytes = unique_name.into_bytes();
        let name_len = name_bytes.len() as u16;
        let local_offset = offset as u32;

        // Local file header (30 bytes + filename)
        out.write_all(&0x0403_4B50u32.to_le_bytes())?;
        out.write_all(&20u16.to_le_bytes())?; // version needed
        out.write_all(&0x0800u16.to_le_bytes())?; // UTF-8 filename flag
        out.write_all(&0u16.to_le_bytes())?; // Stored (method 0)
        out.write_all(&0u16.to_le_bytes())?; // mod time
        out.write_all(&0x5421u16.to_le_bytes())?; // mod date
        out.write_all(&crc.to_le_bytes())?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(&size.to_le_bytes())?;
        out.write_all(&name_len.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?; // extra len
        out.write_all(&name_bytes)?;
        out.write_all(&buf)?;

        offset += 30 + name_bytes.len() as u64 + buf.len() as u64;
        entries.push(Entry {
            name_bytes,
            crc,
            size,
            offset: local_offset,
        });
    }

    let cd_offset = offset as u32;
    let mut cd_size: u32 = 0;
    for entry in &entries {
        let name_len = entry.name_bytes.len() as u16;
        out.write_all(&0x0201_4B50u32.to_le_bytes())?;
        out.write_all(&20u16.to_le_bytes())?; // version made by
        out.write_all(&20u16.to_le_bytes())?; // version needed
        out.write_all(&0x0800u16.to_le_bytes())?; // UTF-8 flag
        out.write_all(&0u16.to_le_bytes())?; // Stored
        out.write_all(&0u16.to_le_bytes())?;
        out.write_all(&0x5421u16.to_le_bytes())?;
        out.write_all(&entry.crc.to_le_bytes())?;
        out.write_all(&entry.size.to_le_bytes())?;
        out.write_all(&entry.size.to_le_bytes())?;
        out.write_all(&name_len.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?;
        out.write_all(&0u16.to_le_bytes())?;
        out.write_all(&0u32.to_le_bytes())?;
        out.write_all(&entry.offset.to_le_bytes())?;
        out.write_all(&entry.name_bytes)?;
        cd_size += 46 + entry.name_bytes.len() as u32;
    }

    let count = entries.len() as u16;
    // End of central directory record
    out.write_all(&0x0605_4B50u32.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&cd_size.to_le_bytes())?;
    out.write_all(&cd_offset.to_le_bytes())?;
    out.write_all(&0u16.to_le_bytes())?;
    out.flush()
}

fn read_stream_bytes(stream: &InMemoryRandomAccessStream) -> Result<Vec<u8>, String> {
    let size = stream.Size().map_err(|e| e.to_string())?;
    let size_usize = usize::try_from(size).map_err(|_| "输出图片过大".to_string())?;
    let input = stream.GetInputStreamAt(0).map_err(|e| e.to_string())?;
    let reader = DataReader::CreateDataReader(&input).map_err(|e| e.to_string())?;
    reader
        .LoadAsync(size_usize as u32)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; size_usize];
    reader.ReadBytes(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

fn decode_bgra_image(
    path: &Path,
    target_size: Option<(u32, u32)>,
) -> Result<(u32, u32, Vec<u8>), String> {
    let abs = validate_ocr_input(path)?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(abs.as_os_str()))
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("打开图片失败: {e}"))?;
    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("解码图片失败: {e}"))?;

    let src_w = decoder.OrientedPixelWidth().map_err(|e| e.to_string())?;
    let src_h = decoder.OrientedPixelHeight().map_err(|e| e.to_string())?;
    if src_w == 0 || src_h == 0 || u64::from(src_w) * u64::from(src_h) > MAX_JOIN_PIXELS {
        return Err("图片像素尺寸过大，请缩小后再试".to_string());
    }

    let (out_w, out_h, transform) = if let Some((tw, th)) = target_size {
        let t = BitmapTransform::new().map_err(|e| e.to_string())?;
        t.SetScaledWidth(tw.max(1)).map_err(|e| e.to_string())?;
        t.SetScaledHeight(th.max(1)).map_err(|e| e.to_string())?;
        t.SetInterpolationMode(BitmapInterpolationMode::Fant)
            .map_err(|e| e.to_string())?;
        (tw.max(1), th.max(1), t)
    } else {
        (src_w, src_h, BitmapTransform::new().map_err(|e| e.to_string())?)
    };

    let pixel_provider = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("读取像素失败: {e}"))?;

    let com_bytes = pixel_provider
        .DetachPixelData()
        .map_err(|e| e.to_string())?;
    Ok((out_w, out_h, com_bytes.to_vec()))
}

fn encode_bgra_with_winrt(
    w: u32,
    h: u32,
    bgra: &[u8],
    is_jpeg: bool,
) -> Result<Vec<u8>, String> {
    let out_stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
    let encoder = if is_jpeg {
        let props = BitmapPropertySet::new().map_err(|e| e.to_string())?;
        let quality_val = PropertyValue::CreateSingle(0.78f32).map_err(|e| e.to_string())?;
        let quality = BitmapTypedValue::Create(&quality_val, PropertyType::Single)
            .map_err(|e| e.to_string())?;
        props
            .Insert(&HSTRING::from("ImageQuality"), &quality)
            .map_err(|e| e.to_string())?;
        BitmapEncoder::CreateWithEncodingOptionsAsync(
            BitmapEncoder::JpegEncoderId().map_err(|e| e.to_string())?,
            &out_stream,
            &props,
        )
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?
    } else {
        BitmapEncoder::CreateAsync(
            BitmapEncoder::PngEncoderId().map_err(|e| e.to_string())?,
            &out_stream,
        )
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?
    };

    let mut data = bgra.to_vec();
    if is_jpeg {
        // Composite alpha onto white background before JPEG encoding
        for px in data.chunks_exact_mut(4) {
            let a = px[3] as u16;
            if a < 255 {
                let inv = 255 - a;
                px[0] = ((px[0] as u16 * a + 255 * inv) / 255) as u8;
                px[1] = ((px[1] as u16 * a + 255 * inv) / 255) as u8;
                px[2] = ((px[2] as u16 * a + 255 * inv) / 255) as u8;
                px[3] = 255;
            }
        }
    }

    encoder
        .SetPixelData(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            w,
            h,
            96.0,
            96.0,
            &data,
        )
        .map_err(|e| e.to_string())?;
    encoder
        .FlushAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("编码图片失败: {e}"))?;
    read_stream_bytes(&out_stream)
}

pub fn run_shelf_tool(op: ShelfToolOp, files: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    if files.is_empty() || files.iter().any(|p| !p.is_file()) {
        return Err("请选择有效的文件（暂不支持文件夹）".to_string());
    }
    let dir = export_dir()?;

    match op {
        ShelfToolOp::Zip => {
            let stem = files[0]
                .file_stem()
                .map(|s| s.to_string_lossy().chars().take(80).collect::<String>())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "archive".to_string());
            let dest = create_unique_export_path(&dir, &format!("{stem}-打包.zip"))?;
            let f = File::create(&dest).map_err(|e| format!("创建 ZIP 失败: {e}"))?;
            let mut writer = BufWriter::with_capacity(128 * 1024, f);
            if let Err(err) = write_zip_archive(files, &mut writer) {
                drop(writer);
                let _ = fs::remove_file(&dest);
                return Err(format!("写入 ZIP 失败: {err}"));
            }
            Ok(vec![dest])
        }
        ShelfToolOp::Compress | ShelfToolOp::Half => {
            let _com = ComGuard::init()?;
            let mut exported = Vec::with_capacity(files.len());
            for path in files {
                let (w, h, bgra) = if op == ShelfToolOp::Half {
                    let (sw, sh, _) = decode_bgra_image(path, None)?;
                    decode_bgra_image(path, Some(((sw / 2).max(1), (sh / 2).max(1))))?
                } else {
                    decode_bgra_image(path, None)?
                };
                let bytes = encode_bgra_with_winrt(w, h, &bgra, op == ShelfToolOp::Compress)?;
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().chars().take(80).collect::<String>())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "image".to_string());
                let suffix = if op == ShelfToolOp::Compress {
                    "压缩.jpg"
                } else {
                    "缩小.png"
                };
                let dest = create_unique_export_path(&dir, &format!("{stem}-{suffix}"))?;
                fs::write(&dest, &bytes).map_err(|e| format!("保存导出图片失败: {e}"))?;
                exported.push(dest);
            }
            Ok(exported)
        }
        ShelfToolOp::Join => {
            if files.len() < 2 {
                return Err("拼长图至少需要 2 张图片".to_string());
            }
            let _com = ComGuard::init()?;
            let (first_w, _, _) = decode_bgra_image(&files[0], None)?;
            let target_w = first_w.min(1440).max(1);
            let mut total_h: u32 = 0;
            let mut rgba_all: Vec<u8> = Vec::new();

            for path in files {
                let (sw, sh, _) = decode_bgra_image(path, None)?;
                let scaled_h = ((u64::from(sh) * u64::from(target_w) + u64::from(sw) / 2)
                    / u64::from(sw))
                .max(1) as u32;
                let new_total_h = total_h.saturating_add(scaled_h);
                if new_total_h > MAX_JOIN_HEIGHT
                    || u64::from(target_w) * u64::from(new_total_h) > MAX_JOIN_PIXELS
                {
                    return Err("拼接后长图尺寸过大，请减少图片数量".to_string());
                }
                let (rw, rh, bgra) = decode_bgra_image(path, Some((target_w, scaled_h)))?;
                debug_assert_eq!(rw, target_w);
                debug_assert_eq!(rh, scaled_h);
                rgba_all.reserve(bgra.len());
                for px in bgra.chunks_exact(4) {
                    rgba_all.push(px[2]);
                    rgba_all.push(px[1]);
                    rgba_all.push(px[0]);
                    rgba_all.push(px[3]);
                }
                total_h = new_total_h;
            }

            let stem = files[0]
                .file_stem()
                .map(|s| s.to_string_lossy().chars().take(80).collect::<String>())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "joined".to_string());
            let dest = create_unique_export_path(&dir, &format!("{stem}-长图.png"))?;
            let f = File::create(&dest).map_err(|e| format!("创建长图文件失败: {e}"))?;
            let mut encoder = png::Encoder::new(BufWriter::new(f), target_w, total_h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|e| format!("写入 PNG 头失败: {e}"))?;
            writer
                .write_image_data(&rgba_all)
                .map_err(|e| format!("写入 PNG 数据失败: {e}"))?;
            Ok(vec![dest])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_sensitive_api_keys_and_private_keys() {
        assert!(is_sensitive_clipboard_text(
            "sk-1234567890abcdef1234567890abcdef"
        ));
        assert!(is_sensitive_clipboard_text(
            "sk-proj-1234567890abcdef123456"
        ));
        assert!(is_sensitive_clipboard_text(
            "ghp_1234567890abcdef1234567890abcdef1234"
        ));
        assert!(is_sensitive_clipboard_text("AKIAIOSFODNN7EXAMPLE"));
        assert!(is_sensitive_clipboard_text(
            "-----BEGIN RSA PRIVATE KEY-----\nMIIE..."
        ));
        assert!(!is_sensitive_clipboard_text("sk-short"));
        assert!(!is_sensitive_clipboard_text(
            "这是一个包含 sk-1234567890abcdef12345678 的普通笔记段落"
        ));
        assert!(!is_sensitive_clipboard_text("hello world"));
    }

    #[test]
    fn abstracts_top_three_sentences_in_original_order() {
        let doc = "第一句是普通的背景介绍内容，字数足够多。\
                   摘要：本季度预计交付 12 项核心功能。\
                   第二句只是普通的背景描述文本，不含任何重点。\
                   结论：整体性能提升 35%，建议按计划发布。\
                   因此我们将在周五完成全部回归测试。";
        let out = abstract_lines(doc);
        assert_eq!(out.len(), 3);
        assert!(out[0].contains("摘要"));
        assert!(out[1].contains("结论"));
        assert!(out[2].contains("因此"));
    }

    #[test]
    fn numbers_colliding_filenames_and_builds_valid_zip() {
        assert_eq!(numbered_filename("报告.pdf", 1), "报告.pdf");
        assert_eq!(numbered_filename("报告.pdf", 2), "报告 (2).pdf");

        let dir = std::env::temp_dir().join(format!("hanbao_zip_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let f1 = dir.join("hello.txt");
        let f2 = dir.join("中文.txt");
        fs::write(&f1, b"hello hanbao").unwrap();
        fs::write(&f2, "你好汉堡".as_bytes()).unwrap();

        let mut zip_bytes = Vec::new();
        write_zip_archive(&[f1.clone(), f2.clone()], &mut zip_bytes).unwrap();
        assert!(zip_bytes.starts_with(b"PK\x03\x04"));
        // Central directory + EOCD signatures present
        assert!(zip_bytes.windows(4).any(|w| w == b"PK\x01\x02"));
        assert!(zip_bytes.windows(4).any(|w| w == b"PK\x05\x06"));

        let _ = fs::remove_file(&f1);
        let _ = fs::remove_file(&f2);
        let _ = fs::remove_dir(&dir);
    }
}
