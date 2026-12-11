//! Active screenshot editor session store, raw binary `PBSH` packet encoder (`D7`),
//! history PNG loader («Редактировать» из Галереи), and background PNG/history/clipboard
//! ingest worker (Blueprint §3.1, §3.5, §3.6).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::coordinator::PixelRect;
use crate::screenshotter::commit::CroppedShot;
use crate::screenshotter::{history, imagefmt};

/// 16-byte raw binary IPC header magic (`b"PBSH"` + u32 width + u32 height + u32 stride).
pub const PBSH_MAGIC: [u8; 4] = *b"PBSH";

/// Maximum active editor sessions retained simultaneously in `ShotStore` before oldest eviction (`M8`).
pub const MAX_ACTIVE_SESSIONS: usize = 4;

/// Maximum combined raw RGBA byte budget retained across all active sessions in `ShotStore` (`M8`).
/// The newest inserted session is always retained even if it alone exceeds the cap.
pub const MAX_TOTAL_RGBA_BYTES: usize = 256 * 1024 * 1024;

/// Callback invoked by the background post-copy worker to feed newly captured screenshots into
/// PrismBar's Win+V clipboard vault (`(png_bytes, width, height, clipboard_seq)`).
pub type ClipboardIngestCallback = Arc<dyn Fn(Vec<u8>, u32, u32, u32) + Send + Sync>;

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
pub struct ShotSession {
    pub id: String,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub origin_desk_rect: PixelRect,
    pub monitor_scale: f32,
    pub created_ms: u64,
    /// Foreground HWND prior to opening the editor so closing the editor restores focus cleanly
    /// via `SetForegroundWindow` without `AttachThreadInput` (`D4`, §3.6).
    pub previous_foreground_hwnd: isize,
    pub png_cache: Arc<OnceLock<Vec<u8>>>,
}

impl ShotSession {
    /// Returns cached PNG bytes, encoding once via `imagefmt::encode_png_fast` if needed.
    pub fn ensure_png(&self) -> Result<Vec<u8>, String> {
        if let Some(existing) = self.png_cache.get() {
            return Ok(existing.clone());
        }
        let encoded = imagefmt::encode_png_fast(self.width, self.height, &self.rgba)?;
        let _ = self.png_cache.set(encoded.clone());
        Ok(encoded)
    }
}

pub struct ShotStore {
    max_sessions: usize,
    max_total_bytes: usize,
    sessions: Mutex<HashMap<String, Arc<ShotSession>>>,
    order: Mutex<Vec<String>>,
}

impl Default for ShotStore {
    fn default() -> Self {
        Self::with_limits(MAX_ACTIVE_SESSIONS, MAX_TOTAL_RGBA_BYTES)
    }
}

static GLOBAL_SHOT_STORE: OnceLock<Arc<ShotStore>> = OnceLock::new();

impl ShotStore {
    pub fn with_capacity(max_sessions: usize) -> Self {
        Self::with_limits(max_sessions, MAX_TOTAL_RGBA_BYTES)
    }

    pub fn with_limits(max_sessions: usize, max_total_bytes: usize) -> Self {
        Self {
            max_sessions: max_sessions.max(1),
            max_total_bytes: max_total_bytes.max(1),
            sessions: Mutex::new(HashMap::new()),
            order: Mutex::new(Vec::new()),
        }
    }

    /// Global singleton reference (preserved for existing `tools_commands.rs` callers).
    pub fn global() -> &'static Self {
        GLOBAL_SHOT_STORE
            .get_or_init(|| Arc::new(Self::default()))
            .as_ref()
    }

    /// Shared `Arc<ShotStore>` handle pointing to the exact same singleton as [`Self::global`].
    pub fn shared() -> Arc<Self> {
        Arc::clone(GLOBAL_SHOT_STORE.get_or_init(|| Arc::new(Self::default())))
    }

    /// Inserts `session`, evicting the oldest session(s) whenever active count exceeds capacity.
    pub fn insert(&self, session: ShotSession) -> Arc<ShotSession> {
        let id = session.id.clone();
        let arc = Arc::new(session);

        let mut map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        let mut ord = self.order.lock().unwrap_or_else(|e| e.into_inner());

        if map.contains_key(&id) {
            ord.retain(|existing| existing != &id);
        }
        map.insert(id.clone(), Arc::clone(&arc));
        ord.push(id);

        let mut total_bytes: usize = map.values().map(|s| s.rgba.len()).sum();
        while map.len() > self.max_sessions
            || (map.len() > 1 && total_bytes > self.max_total_bytes)
        {
            if let Some(oldest_id) = ord.first().cloned() {
                ord.remove(0);
                if let Some(evicted) = map.remove(&oldest_id) {
                    total_bytes = total_bytes.saturating_sub(evicted.rgba.len());
                }
            } else {
                break;
            }
        }

        arc
    }

    /// Creates and stores a new `ShotSession` from a freshly captured [`CroppedShot`].
    pub fn create_from_crop(
        &self,
        crop: CroppedShot,
        previous_foreground_hwnd: isize,
    ) -> Arc<ShotSession> {
        let created_ms = now_unix_ms();
        let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("shot-{created_ms}-{seq}");
        let session = ShotSession {
            id,
            rgba: crop.rgba,
            width: crop.width,
            height: crop.height,
            origin_desk_rect: crop.origin_desk_rect,
            monitor_scale: crop.monitor_scale,
            created_ms,
            previous_foreground_hwnd,
            png_cache: Arc::new(OnceLock::new()),
        };
        self.insert(session)
    }

    /// Loads an existing screenshot PNG from the default history directory into an active
    /// `ShotSession` (for «Редактировать» from Gallery), pre-seeding `png_cache` so the PNG
    /// does not need to be re-encoded if re-copied unmodified.
    pub fn load_from_history(
        &self,
        name: &str,
        previous_foreground_hwnd: isize,
    ) -> Result<Arc<ShotSession>, String> {
        self.load_from_history_in(&history::history_dir(), name, previous_foreground_hwnd)
    }

    /// Same as [`Self::load_from_history`], reading from an explicit directory (testable).
    pub fn load_from_history_in(
        &self,
        dir: &Path,
        name: &str,
        previous_foreground_hwnd: isize,
    ) -> Result<Arc<ShotSession>, String> {
        let png_bytes = history::read_history_png_in(dir, name)?;
        let (width, height, rgba) = imagefmt::decode_png_rgba(&png_bytes)?;
        let created_ms = now_unix_ms();
        let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
        let png_cache = Arc::new(OnceLock::new());
        let _ = png_cache.set(png_bytes);

        let session = ShotSession {
            id: format!("hist-{created_ms}-{seq}"),
            rgba,
            width,
            height,
            origin_desk_rect: PixelRect::new(0, 0, width as i32, height as i32),
            monitor_scale: 1.0,
            created_ms,
            previous_foreground_hwnd,
            png_cache,
        };
        Ok(self.insert(session))
    }

    pub fn get(&self, id: &str) -> Option<Arc<ShotSession>> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
    }

    pub fn remove(&self, id: &str) -> Option<Arc<ShotSession>> {
        let removed = self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if removed.is_some() {
            self.order
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .retain(|k| k != id);
        }
        removed
    }

    pub fn latest_id(&self) -> Option<String> {
        self.order
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last()
            .cloned()
    }

    pub fn len(&self) -> usize {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.order
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

/// Encodes RGBA pixel bytes with the 16-byte `PBSH` header for Tauri v2 raw binary IPC (`D7`),
/// matching `src/lib/toolsIpc.ts::decodePbshPixels` byte-for-byte.
pub fn encode_pbsh_packet(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let stride = width.saturating_mul(4);
    let mut out = Vec::with_capacity(16 + rgba.len());
    out.extend_from_slice(&PBSH_MAGIC);
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&stride.to_le_bytes());
    out.extend_from_slice(rgba);
    out
}

/// Decodes a `PBSH` raw binary IPC packet into `(width, height, stride, rgba_slice)`.
pub fn decode_pbsh_packet(packet: &[u8]) -> Result<(u32, u32, u32, &[u8]), String> {
    if packet.len() < 16 {
        return Err("Пакет PBSH повреждён: слишком короткий заголовок".to_string());
    }
    if packet[0..4] != PBSH_MAGIC {
        return Err("Неверная сигнатура пакета PBSH".to_string());
    }
    let width = u32::from_le_bytes([packet[4], packet[5], packet[6], packet[7]]);
    let height = u32::from_le_bytes([packet[8], packet[9], packet[10], packet[11]]);
    let stride = u32::from_le_bytes([packet[12], packet[13], packet[14], packet[15]]);
    let expected = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "Переполнение размера кадра PBSH".to_string())?;
    if width == 0 || height == 0 || stride < width.saturating_mul(4) || packet.len() < 16 + expected
    {
        return Err("Некорректные размеры кадра PBSH".to_string());
    }
    Ok((width, height, stride, &packet[16..16 + expected]))
}

/// Parameters for the background post-copy worker (single PNG encode -> cache + history + Win+V).
pub struct PostCopyJob {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub png_cache: Arc<OnceLock<Vec<u8>>>,
    pub keep_history: bool,
    pub history_limit: u32,
    pub history_days: u32,
    pub feed_clipboard_history: bool,
    pub clipboard_seq: u32,
    pub on_clipboard_ingest_png: Option<ClipboardIngestCallback>,
}

/// Executes [`PostCopyJob`] synchronously (called on a background worker thread or directly in tests):
/// 1. Encodes PNG ONCE into `job.png_cache` (shared with delayed-render `"PNG"` clipboard state!).
/// 2. Persists into history + cached 360 px thumbnail + prunes retention when `keep_history` is on.
/// 3. Invokes `on_clipboard_ingest_png` when `feed_clipboard_history` is on (for Win+V vault).
pub fn run_post_copy_job_in(job: PostCopyJob, history_dir: &Path) -> Result<Vec<u8>, String> {
    let png_bytes = if let Some(cached) = job.png_cache.get() {
        cached.clone()
    } else {
        let encoded = imagefmt::encode_png_fast(job.width, job.height, &job.rgba)?;
        let _ = job.png_cache.set(encoded.clone());
        encoded
    };

    if job.keep_history {
        let _ = history::add_history_png_with_rgba_in(
            history_dir,
            &png_bytes,
            job.width,
            job.height,
            &job.rgba,
            job.history_limit,
            job.history_days,
        );
    }

    if job.feed_clipboard_history {
        if let Some(cb) = job.on_clipboard_ingest_png {
            cb(
                png_bytes.clone(),
                job.width,
                job.height,
                job.clipboard_seq,
            );
        }
    }

    Ok(png_bytes)
}

/// Spawns a detached background worker thread running [`run_post_copy_job_in`] against the default
/// PrismBar screenshot history directory so the capture thread returns immediately.
pub fn spawn_post_copy_worker(job: PostCopyJob) {
    let _ = std::thread::Builder::new()
        .name("prismbar-shot-post".to_string())
        .spawn(move || {
            let dir = history::history_dir();
            let _ = run_post_copy_job_in(job, &dir);
        });
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn sample_crop(tag: u8) -> CroppedShot {
        CroppedShot {
            width: 4,
            height: 3,
            rgba: vec![tag; 4 * 3 * 4],
            origin_desk_rect: PixelRect::new(10, 20, 14, 23),
            monitor_scale: 1.5,
        }
    }

    #[test]
    fn pbsh_packet_round_trip_and_corruption_checks() {
        let rgba: Vec<u8> = (0..(5 * 4 * 4)).map(|i| (i * 7) as u8).collect();
        let packet = encode_pbsh_packet(5, 4, &rgba);
        assert_eq!(&packet[0..4], b"PBSH");
        assert_eq!(packet.len(), 16 + rgba.len());

        let (w, h, stride, pixels) = decode_pbsh_packet(&packet).expect("decode pbsh");
        assert_eq!((w, h, stride), (5, 4, 20));
        assert_eq!(pixels, rgba.as_slice());

        // Short header rejected
        assert!(decode_pbsh_packet(&packet[..10]).is_err());
        // Bad magic rejected
        let mut bad_magic = packet.clone();
        bad_magic[0] = b'X';
        assert!(decode_pbsh_packet(&bad_magic).is_err());
        // Truncated payload rejected
        assert!(decode_pbsh_packet(&packet[..packet.len() - 1]).is_err());
    }

    #[test]
    fn shot_store_evicts_oldest_when_capacity_exceeded() {
        let store = ShotStore::with_capacity(3);
        let s1 = store.create_from_crop(sample_crop(1), 101);
        let s2 = store.create_from_crop(sample_crop(2), 102);
        let s3 = store.create_from_crop(sample_crop(3), 103);
        assert_eq!(store.len(), 3);
        assert_eq!(s1.previous_foreground_hwnd, 101);

        let s4 = store.create_from_crop(sample_crop(4), 104);
        assert_eq!(store.len(), 3);
        assert!(store.get(&s1.id).is_none(), "oldest session must be evicted");
        assert!(store.get(&s2.id).is_some());
        assert!(store.get(&s3.id).is_some());
        assert!(store.get(&s4.id).is_some());
        assert_eq!(store.latest_id().as_deref(), Some(s4.id.as_str()));

        assert!(store.remove(&s2.id).is_some());
        assert_eq!(store.len(), 2);
        store.clear();
        assert!(store.is_empty());
    }

    #[test]
    fn shot_store_evicts_oldest_when_rgba_byte_cap_exceeded() {
        // Each sample_crop is 4*3*4 = 48 bytes; cap at 100 bytes -> max 2 sessions even when count cap is 10.
        let store = ShotStore::with_limits(10, 100);
        let s1 = store.create_from_crop(sample_crop(1), 1);
        let s2 = store.create_from_crop(sample_crop(2), 2);
        assert_eq!(store.len(), 2);

        let s3 = store.create_from_crop(sample_crop(3), 3);
        assert_eq!(store.len(), 2, "byte cap must evict oldest session");
        assert!(store.get(&s1.id).is_none());
        assert!(store.get(&s2.id).is_some());
        assert!(store.get(&s3.id).is_some());

        // Single huge session larger than cap is still retained alone (never evicts newest).
        let huge = CroppedShot {
            width: 10,
            height: 10,
            rgba: vec![9; 10 * 10 * 4], // 400 bytes > 100
            origin_desk_rect: PixelRect::new(0, 0, 10, 10),
            monitor_scale: 1.0,
        };
        let s4 = store.create_from_crop(huge, 4);
        assert_eq!(store.len(), 1);
        assert!(store.get(&s4.id).is_some());
    }

    #[test]
    fn post_copy_job_caches_png_writes_history_calls_ingest_and_reloads_for_edit() {
        let tmp = std::env::temp_dir().join(format!(
            "prismbar-shot-store-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);

        let rgba: Vec<u8> = (0..(8 * 6 * 4))
            .map(|i| if i % 4 == 3 { 255 } else { (i * 13) as u8 })
            .collect();
        let cache = Arc::new(OnceLock::new());
        let ingest_calls = Arc::new(AtomicUsize::new(0));
        let ingest_seq = Arc::new(AtomicUsize::new(0));

        let calls_c = Arc::clone(&ingest_calls);
        let seq_c = Arc::clone(&ingest_seq);
        let job = PostCopyJob {
            width: 8,
            height: 6,
            rgba: rgba.clone(),
            png_cache: Arc::clone(&cache),
            keep_history: true,
            history_limit: 50,
            history_days: 30,
            feed_clipboard_history: true,
            clipboard_seq: 777,
            on_clipboard_ingest_png: Some(Arc::new(move |png, w, h, seq| {
                assert!(!png.is_empty());
                assert_eq!((w, h), (8, 6));
                calls_c.fetch_add(1, Ordering::SeqCst);
                seq_c.store(seq as usize, Ordering::SeqCst);
            })),
        };

        let png = run_post_copy_job_in(job, &tmp).expect("run_post_copy_job_in");
        assert_eq!(cache.get().map(Vec::as_slice), Some(png.as_slice()));
        assert_eq!(ingest_calls.load(Ordering::SeqCst), 1);
        assert_eq!(ingest_seq.load(Ordering::SeqCst), 777);

        // Reload saved history item back into ShotStore for «Редактировать» from Gallery!
        let items = history::list_history_in(&tmp, 0, 10);
        assert_eq!(items.len(), 1);
        let store = ShotStore::with_capacity(4);
        let loaded = store
            .load_from_history_in(&tmp, &items[0].name, 4242)
            .expect("load_from_history_in");
        assert_eq!((loaded.width, loaded.height), (8, 6));
        assert_eq!(loaded.rgba, rgba);
        assert_eq!(loaded.previous_foreground_hwnd, 4242);
        assert!(loaded.png_cache.get().is_some());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
