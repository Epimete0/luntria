//! A best-effort copy of the driver's compilation cache. Never transfer weights or chat history here.
use crate::{error::Result, hex, kernel::Kernel, store};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const CHUNK: usize = 8 << 20;
const MAX: usize = 16 * CHUNK;

#[derive(Debug, Clone, Deserialize)]
pub struct Slot {
    key: String,
    folder: String,
    sha256: Option<String>,
}

impl Slot {
    fn valid(&self) -> bool {
        self.key.len() == 64 && self.key.bytes().all(|c| c.is_ascii_hexdigit())
            && self.folder.starts_with('/') && self.folder.ends_with(&format!("/fragua/cuda/{}", self.key))
            && !self.folder.contains("..")
    }
}

pub(crate) struct Cache {
    dir: PathBuf,
    seen: Arc<Mutex<Option<String>>>,
    saving: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

fn read(path: &Path) -> Option<Vec<u8>> {
    if std::fs::metadata(path).ok()?.len() > MAX as u64 + 32 {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    (data.len() > 32 && Sha256::digest(&data[32..])[..] == data[..32]).then_some(data)
}

impl Cache {
    pub fn new(home: &Path) -> Self {
        Self { dir: home.join("cuda"), seen: Arc::default(), saving: Mutex::default() }
    }

    pub async fn complete(&self) {
        let work = self.saving.lock().unwrap().take();
        if let Some(work) = work {
            let _ = work.await;
        }
    }

    pub fn clear(&self) -> Result<()> {
        let files = match std::fs::read_dir(&self.dir) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            result => result?,
        };
        for file in files {
            let file = file?;
            let name = file.file_name();
            if file.file_type()?.is_file() && name.len() == 64 && name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit) {
                std::fs::remove_file(file.path())?;
            }
        }
        self.seen.lock().unwrap().take();
        Ok(())
    }

    /// The worker starts immediately and ignores transfers that are still in progress.
    pub fn restore(&self, k: Kernel, slot: Slot) {
        if !slot.valid() {
            return;
        }
        let path = self.dir.join(slot.key);
        tokio::spawn(async move {
            let Ok(Some(data)) = tokio::task::spawn_blocking(move || read(&path)).await else { return };
            let chunks = data[32..].chunks(CHUNK);
            let meta = json!({"chunks": chunks.len(), "sha256": hex(&data[..32])});
            for (i, chunk) in chunks.enumerate() {
                if k.put(&format!("{}/chunk{i}", slot.folder), chunk).await.is_err() {
                    return;
                }
            }
            let _ = k.put(&format!("{}/incoming.json", slot.folder), meta.to_string().as_bytes()).await;
        });
    }

    pub fn save(&self, k: Kernel, slot: &Slot) {
        if !slot.valid() {
            return;
        }
        let Some(sha) = slot.sha256.clone().filter(|s| s.len() == 64) else { return };
        let stamp = format!("{}-{sha}", slot.key);
        let seen = self.seen.clone();
        if seen.lock().unwrap().replace(stamp.clone()) == Some(stamp.clone()) {
            return;
        }
        let path = self.dir.join(&slot.key);
        let remote = format!("{}/compiled.zip", slot.folder);
        *self.saving.lock().unwrap() = Some(tokio::spawn(async move {
            let saved = async {
                let check = path.clone();
                let existing = tokio::task::spawn_blocking(move || read(&check).map(|data| hex(&data[..32]))).await.ok()?;
                if existing.as_ref() == Some(&sha) {
                    return Some(());
                }
                let data = k.get_limited(&remote, MAX).await.ok()?;
                tokio::task::spawn_blocking(move || persist(&path, data, &sha).ok()).await.ok()?
            }.await;
            if saved.is_none() {
                let mut last = seen.lock().unwrap();
                if last.as_ref() == Some(&stamp) {
                    *last = None;
                }
            }
        }));
    }
}

fn persist(path: &Path, mut data: Vec<u8>, sha: &str) -> Result<()> {
    let digest = Sha256::digest(&data);
    if data.is_empty() || hex(&digest) != sha {
        return Err(crate::error::Error::new(crate::error::Code::Network, "cache checksum mismatch"));
    }
    data.splice(0..0, digest);
    store::write_bytes(path, &data)
}

#[test]
fn clear_removes_only_cache_entries() {
    let home = tempfile::tempdir().unwrap();
    let cache = Cache::new(home.path());
    cache.clear().unwrap();
    let file = cache.dir.join("1".repeat(64));
    let keep = cache.dir.join("notes");
    let data = b"test".to_vec();
    let hash = hex(&Sha256::digest(&data));
    persist(&file, data, &hash).unwrap();
    store::write_bytes(&keep, b"keep").unwrap();
    assert!(read(&file).is_some());
    cache.clear().unwrap();
    assert!(!file.exists());
    assert!(keep.exists());
}
