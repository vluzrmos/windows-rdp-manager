use std::fs::{self, File};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use chrono::Local;
use image::codecs::jpeg::JpegEncoder;
use image::{ColorType, ImageFormat, RgbaImage};

const RECORDING_FPS: u32 = 10;
const RECORDING_JPEG_QUALITY: u8 = 82;

/// Diretório padrão para capturas de tela e gravações de vídeo.
pub fn default_capture_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE")
        && !profile.trim().is_empty()
    {
        return PathBuf::from(profile)
            .join("Pictures")
            .join("Windows RDP Manager");
    }
    PathBuf::from("captures")
}

/// Resolve o diretório de capturas a partir da configuração do usuário.
pub fn resolve_capture_dir(configured: &str) -> PathBuf {
    let trimmed = configured.trim();
    if trimmed.is_empty() {
        default_capture_dir()
    } else {
        PathBuf::from(trimmed)
    }
}

fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len().min(48));
    for ch in name.chars() {
        if out.len() >= 48 {
            break;
        }
        let invalid = matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            || ch.is_control();
        if invalid {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty() {
        "sessao".to_string()
    } else {
        trimmed.replace(' ', "_")
    }
}

fn unique_capture_path(dir: &Path, prefix: &str, conn_name: &str, ext: &str) -> PathBuf {
    let safe = sanitize_filename(conn_name);
    let now = Local::now();
    let ts = now.format("%Y-%m-%d_%H-%M-%S");
    let candidate = dir.join(format!("{prefix}_{safe}_{ts}.{ext}"));
    if !candidate.exists() {
        return candidate;
    }
    let ms = now.format("%3f");
    dir.join(format!("{prefix}_{safe}_{ts}_{ms}.{ext}"))
}

/// Salva o frame BGRA como PNG no diretório configurado e copia a imagem para a
/// área de transferência do Windows (`CF_DIB`).
pub fn save_screenshot_and_copy(
    bgra: &[u8],
    width: u32,
    height: u32,
    conn_name: &str,
    dir: &Path,
) -> Result<PathBuf> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| anyhow!("Dimensões de frame inválidas"))?;
    if bgra.len() < expected || width == 0 || height == 0 {
        return Err(anyhow!("Frame vazio ou incompleto para captura de tela"));
    }

    fs::create_dir_all(dir)
        .with_context(|| format!("Não foi possível criar diretório {}", dir.display()))?;

    let mut rgba = vec![0u8; expected];
    for (src, dst) in bgra[..expected].chunks_exact(4).zip(rgba.chunks_exact_mut(4)) {
        dst[0] = src[2]; // R
        dst[1] = src[1]; // G
        dst[2] = src[0]; // B
        dst[3] = 255;    // A
    }

    let img = RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| anyhow!("Falha ao montar imagem RGBA"))?;
    let path = unique_capture_path(dir, "screenshot", conn_name, "png");
    img.save_with_format(&path, ImageFormat::Png)
        .with_context(|| format!("Falha ao salvar PNG em {}", path.display()))?;

    copy_bgra_to_clipboard(&bgra[..expected], width, height)?;

    Ok(path)
}

/// Copia um buffer BGRA 32bpp para a área de transferência do Windows como `CF_DIB`
/// (bottom-up para máxima compatibilidade entre aplicativos Windows).
#[cfg(windows)]
fn copy_bgra_to_clipboard(bgra: &[u8], width: u32, height: u32) -> Result<()> {
    use std::mem::size_of;
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    const CF_DIB: u32 = 8;

    let row_bytes = (width as usize) * 4;
    let pixel_bytes = row_bytes * (height as usize);
    let header_size = size_of::<BITMAPINFOHEADER>();
    let total_size = header_size + pixel_bytes;

    let header = BITMAPINFOHEADER {
        biSize: header_size as u32,
        biWidth: width as i32,
        biHeight: height as i32, // positivo = bottom-up DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: pixel_bytes as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };

    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, total_size)
            .context("Falha ao alocar memória para área de transferência")?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            return Err(anyhow!("GlobalLock retornou nulo"));
        }

        std::ptr::copy_nonoverlapping(
            &header as *const BITMAPINFOHEADER as *const u8,
            ptr,
            header_size,
        );

        let dst_pixels = ptr.add(header_size);
        // Copia linhas invertidas verticalmente (bottom-up)
        for y in 0..(height as usize) {
            let src_y = (height as usize) - 1 - y;
            let src_off = src_y * row_bytes;
            let dst_off = y * row_bytes;
            std::ptr::copy_nonoverlapping(
                bgra.as_ptr().add(src_off),
                dst_pixels.add(dst_off),
                row_bytes,
            );
        }

        let _ = GlobalUnlock(hmem);

        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if !opened {
            let _ = GlobalFree(Some(hmem));
            return Err(anyhow!("Área de transferência ocupada por outro aplicativo"));
        }

        let _ = EmptyClipboard();
        let set_res = SetClipboardData(CF_DIB, Some(HANDLE(hmem.0)));
        let _ = CloseClipboard();

        if set_res.is_err() {
            let _ = GlobalFree(Some(hmem));
            return Err(anyhow!("Falha ao gravar imagem na área de transferência"));
        }
    }

    Ok(())
}

#[cfg(not(windows))]
fn copy_bgra_to_clipboard(_bgra: &[u8], _width: u32, _height: u32) -> Result<()> {
    Ok(())
}

struct SharedFrame {
    bgra: Arc<Vec<u8>>,
    width: u32,
    height: u32,
}

/// Gravador de vídeo em background para uma sessão RDP (container RIFF AVI com stream MJPEG).
/// Salva somente em arquivo no diretório configurado (sem área de transferência).
pub struct SessionRecorder {
    latest: Arc<Mutex<SharedFrame>>,
    stop_flag: Arc<AtomicBool>,
    path: PathBuf,
    worker: Option<JoinHandle<Result<u32>>>,
}

impl SessionRecorder {
    pub fn start(
        initial_bgra: Arc<Vec<u8>>,
        width: u32,
        height: u32,
        conn_name: &str,
        dir: &Path,
    ) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(anyhow!("Sem imagem disponível para iniciar gravação"));
        }
        fs::create_dir_all(dir)
            .with_context(|| format!("Não foi possível criar diretório {}", dir.display()))?;

        let path = unique_capture_path(dir, "gravacao", conn_name, "avi");
        let file = File::create(&path)
            .with_context(|| format!("Não foi possível criar arquivo {}", path.display()))?;

        let latest = Arc::new(Mutex::new(SharedFrame {
            bgra: initial_bgra,
            width,
            height,
        }));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let latest_bg = Arc::clone(&latest);
        let stop_bg = Arc::clone(&stop_flag);

        let worker = thread::Builder::new()
            .name("rdp-recorder".to_string())
            .spawn(move || record_avi_loop(file, width, height, latest_bg, stop_bg))
            .context("Falha ao iniciar thread de gravação")?;

        Ok(Self {
            latest,
            stop_flag,
            path,
            worker: Some(worker),
        })
    }

    /// Atualiza o último frame disponível sem bloquear a thread da UI.
    pub fn update_frame(&self, bgra: Arc<Vec<u8>>, width: u32, height: u32) {
        if let Ok(mut guard) = self.latest.try_lock() {
            guard.bgra = bgra;
            guard.width = width;
            guard.height = height;
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Finaliza a gravação e garante que o cabeçalho/índice do AVI seja gravado.
    pub fn stop(mut self) -> Result<(PathBuf, u32)> {
        self.stop_flag.store(true, Ordering::Release);
        let frames = if let Some(handle) = self.worker.take() {
            match handle.join() {
                Ok(res) => res?,
                Err(_) => return Err(anyhow!("Thread de gravação encerrada inesperadamente")),
            }
        } else {
            0
        };
        Ok((self.path.clone(), frames))
    }
}

impl Drop for SessionRecorder {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn bgra_to_rgb_fitted(
    bgra: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    rgb_out: &mut Vec<u8>,
) {
    let needed = (dst_w as usize) * (dst_h as usize) * 3;
    rgb_out.resize(needed, 0);

    if src_w == dst_w && src_h == dst_h && bgra.len() >= (src_w as usize) * (src_h as usize) * 4 {
        for (src, dst) in bgra
            .chunks_exact(4)
            .zip(rgb_out.chunks_exact_mut(3))
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
        }
        return;
    }

    if src_w == 0 || src_h == 0 || bgra.len() < (src_w as usize) * (src_h as usize) * 4 {
        rgb_out.fill(0);
        return;
    }

    // Nearest-neighbor resize caso a resolução remota mude durante a gravação
    for dy in 0..dst_h {
        let sy = ((dy as u64) * (src_h as u64) / (dst_h as u64)) as usize;
        for dx in 0..dst_w {
            let sx = ((dx as u64) * (src_w as u64) / (dst_w as u64)) as usize;
            let s_off = (sy * (src_w as usize) + sx) * 4;
            let d_off = ((dy as usize) * (dst_w as usize) + (dx as usize)) * 3;
            rgb_out[d_off] = bgra[s_off + 2];
            rgb_out[d_off + 1] = bgra[s_off + 1];
            rgb_out[d_off + 2] = bgra[s_off];
        }
    }
}

struct AviIndexEntry {
    offset: u32,
    size: u32,
}

fn record_avi_loop(
    file: File,
    width: u32,
    height: u32,
    latest: Arc<Mutex<SharedFrame>>,
    stop_flag: Arc<AtomicBool>,
) -> Result<u32> {
    let mut writer = BufWriter::new(file);

    // --- Cabeçalho RIFF AVI 1.0 (MJPEG) ---
    writer.write_all(b"RIFF")?;
    let riff_size_pos = writer.stream_position()?;
    writer.write_all(&0u32.to_le_bytes())?;
    writer.write_all(b"AVI ")?;

    // LIST 'hdrl'
    writer.write_all(b"LIST")?;
    let hdrl_size_pos = writer.stream_position()?;
    writer.write_all(&0u32.to_le_bytes())?;
    let hdrl_start = writer.stream_position()?;
    writer.write_all(b"hdrl")?;

    // 'avih' (Main AVI Header, 56 bytes)
    writer.write_all(b"avih")?;
    writer.write_all(&56u32.to_le_bytes())?;
    let microsec_per_frame = 1_000_000u32 / RECORDING_FPS;
    writer.write_all(&microsec_per_frame.to_le_bytes())?; // dwMicroSecPerFrame
    writer.write_all(&0u32.to_le_bytes())?;               // dwMaxBytesPerSec
    writer.write_all(&0u32.to_le_bytes())?;               // dwPaddingGranularity
    writer.write_all(&0x10u32.to_le_bytes())?;            // dwFlags (AVIF_HASINDEX)
    let avih_frames_pos = writer.stream_position()?;
    writer.write_all(&0u32.to_le_bytes())?;               // dwTotalFrames
    writer.write_all(&0u32.to_le_bytes())?;               // dwInitialFrames
    writer.write_all(&1u32.to_le_bytes())?;               // dwStreams
    writer.write_all(&0u32.to_le_bytes())?;               // dwSuggestedBufferSize
    writer.write_all(&width.to_le_bytes())?;              // dwWidth
    writer.write_all(&height.to_le_bytes())?;             // dwHeight
    writer.write_all(&[0u8; 16])?;                        // dwReserved[4]

    // LIST 'strl'
    writer.write_all(b"LIST")?;
    let strl_size_pos = writer.stream_position()?;
    writer.write_all(&0u32.to_le_bytes())?;
    let strl_start = writer.stream_position()?;
    writer.write_all(b"strl")?;

    // 'strh' (Stream Header, 56 bytes)
    writer.write_all(b"strh")?;
    writer.write_all(&56u32.to_le_bytes())?;
    writer.write_all(b"vids")?;                           // fccType
    writer.write_all(b"MJPG")?;                           // fccHandler
    writer.write_all(&0u32.to_le_bytes())?;               // dwFlags
    writer.write_all(&0u16.to_le_bytes())?;               // wPriority
    writer.write_all(&0u16.to_le_bytes())?;               // wLanguage
    writer.write_all(&0u32.to_le_bytes())?;               // dwInitialFrames
    writer.write_all(&1u32.to_le_bytes())?;               // dwScale
    writer.write_all(&RECORDING_FPS.to_le_bytes())?;      // dwRate
    writer.write_all(&0u32.to_le_bytes())?;               // dwStart
    let strh_length_pos = writer.stream_position()?;
    writer.write_all(&0u32.to_le_bytes())?;               // dwLength
    writer.write_all(&0u32.to_le_bytes())?;               // dwSuggestedBufferSize
    writer.write_all(&10_000u32.to_le_bytes())?;          // dwQuality
    writer.write_all(&0u32.to_le_bytes())?;               // dwSampleSize
    writer.write_all(&0i16.to_le_bytes())?;               // rcFrame.left
    writer.write_all(&0i16.to_le_bytes())?;               // rcFrame.top
    writer.write_all(&(width as i16).to_le_bytes())?;     // rcFrame.right
    writer.write_all(&(height as i16).to_le_bytes())?;    // rcFrame.bottom

    // 'strf' (BITMAPINFOHEADER, 40 bytes)
    writer.write_all(b"strf")?;
    writer.write_all(&40u32.to_le_bytes())?;
    writer.write_all(&40u32.to_le_bytes())?;              // biSize
    writer.write_all(&(width as i32).to_le_bytes())?;     // biWidth
    writer.write_all(&(height as i32).to_le_bytes())?;    // biHeight
    writer.write_all(&1u16.to_le_bytes())?;               // biPlanes
    writer.write_all(&24u16.to_le_bytes())?;              // biBitCount
    writer.write_all(b"MJPG")?;                           // biCompression
    let img_size = width * height * 3;
    writer.write_all(&img_size.to_le_bytes())?;           // biSizeImage
    writer.write_all(&0i32.to_le_bytes())?;               // biXPelsPerMeter
    writer.write_all(&0i32.to_le_bytes())?;               // biYPelsPerMeter
    writer.write_all(&0u32.to_le_bytes())?;               // biClrUsed
    writer.write_all(&0u32.to_le_bytes())?;               // biClrImportant

    let strl_end = writer.stream_position()?;
    let hdrl_end = strl_end;

    // LIST 'movi'
    writer.write_all(b"LIST")?;
    let movi_size_pos = writer.stream_position()?;
    writer.write_all(&0u32.to_le_bytes())?;
    let movi_start = writer.stream_position()?;
    writer.write_all(b"movi")?;

    let frame_interval = Duration::from_millis(1000 / RECORDING_FPS as u64);
    let mut rgb_buf = Vec::new();
    let mut cached_jpeg: Vec<u8> = Vec::new();
    let mut last_encoded_ptr: Option<*const Vec<u8>> = None;
    let mut index: Vec<AviIndexEntry> = Vec::new();
    let mut next_tick = Instant::now();

    loop {
        let (frame_arc, fw, fh) = {
            let guard = latest.lock().map_err(|_| anyhow!("Lock de frame falhou"))?;
            (Arc::clone(&guard.bgra), guard.width, guard.height)
        };

        let cur_ptr = Arc::as_ptr(&frame_arc);
        if last_encoded_ptr != Some(cur_ptr) || cached_jpeg.is_empty() {
            bgra_to_rgb_fitted(&frame_arc, fw, fh, width, height, &mut rgb_buf);
            cached_jpeg.clear();
            let mut enc = JpegEncoder::new_with_quality(&mut cached_jpeg, RECORDING_JPEG_QUALITY);
            enc.encode(&rgb_buf, width, height, ColorType::Rgb8.into())
                .context("Falha ao codificar frame JPEG")?;
            last_encoded_ptr = Some(cur_ptr);
        }

        let chunk_pos = writer.stream_position()?;
        let offset_from_movi = (chunk_pos - movi_start) as u32;
        let jpeg_len = cached_jpeg.len() as u32;

        writer.write_all(b"00dc")?;
        writer.write_all(&jpeg_len.to_le_bytes())?;
        writer.write_all(&cached_jpeg)?;
        if jpeg_len % 2 == 1 {
            writer.write_all(&[0u8])?;
        }

        index.push(AviIndexEntry {
            offset: offset_from_movi,
            size: jpeg_len,
        });

        if stop_flag.load(Ordering::Acquire) {
            break;
        }

        next_tick += frame_interval;
        let now = Instant::now();
        if next_tick > now {
            let wait = next_tick - now;
            // Dorme em fatias curtas para responder rápido ao botão "Parar gravação"
            let mut remaining = wait;
            while remaining > Duration::ZERO {
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let step = remaining.min(Duration::from_millis(25));
                thread::sleep(step);
                remaining = remaining.saturating_sub(step);
            }
            if stop_flag.load(Ordering::Acquire) {
                break;
            }
        } else {
            next_tick = now;
        }
    }

    let movi_end = writer.stream_position()?;

    // 'idx1' (Índice de frames para seek funcionar em qualquer player)
    let idx1_size = (index.len() * 16) as u32;
    writer.write_all(b"idx1")?;
    writer.write_all(&idx1_size.to_le_bytes())?;
    for entry in &index {
        writer.write_all(b"00dc")?;
        writer.write_all(&0x10u32.to_le_bytes())?; // AVIIF_KEYFRAME
        writer.write_all(&entry.offset.to_le_bytes())?;
        writer.write_all(&entry.size.to_le_bytes())?;
    }

    let file_end = writer.stream_position()?;
    let frame_count = index.len() as u32;

    // Atualiza tamanhos e contadores no cabeçalho
    writer.seek(SeekFrom::Start(riff_size_pos))?;
    writer.write_all(&((file_end - 8) as u32).to_le_bytes())?;

    writer.seek(SeekFrom::Start(hdrl_size_pos))?;
    writer.write_all(&((hdrl_end - hdrl_start) as u32).to_le_bytes())?;

    writer.seek(SeekFrom::Start(strl_size_pos))?;
    writer.write_all(&((strl_end - strl_start) as u32).to_le_bytes())?;

    writer.seek(SeekFrom::Start(avih_frames_pos))?;
    writer.write_all(&frame_count.to_le_bytes())?;

    writer.seek(SeekFrom::Start(strh_length_pos))?;
    writer.write_all(&frame_count.to_le_bytes())?;

    writer.seek(SeekFrom::Start(movi_size_pos))?;
    writer.write_all(&((movi_end - movi_start) as u32).to_le_bytes())?;

    writer.flush()?;
    Ok(frame_count)
}
