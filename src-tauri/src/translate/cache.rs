use crate::storage::db::Database;
use lru::LruCache;
use parking_lot::Mutex;
use std::num::NonZeroUsize;
use std::sync::Arc;

pub struct TranslateCache {
    l1: Mutex<LruCache<[u8; 32], (String, String)>>,
    db: Arc<Database>,
}

impl TranslateCache {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            l1: Mutex::new(LruCache::new(NonZeroUsize::new(512).unwrap())),
            db,
        }
    }

    /// Full 256-bit BLAKE3 content hash (eliminates oxo-ocr v0.1.4 120-char prefix collisions).
    pub fn key(provider: &str, from: &str, to: &str, text: &str) -> [u8; 32] {
        let mut hasher = blake3::Hasher::new();
        hasher.update(provider.as_bytes());
        hasher.update(b"\0");
        hasher.update(from.as_bytes());
        hasher.update(b"\0");
        hasher.update(to.as_bytes());
        hasher.update(b"\0");
        hasher.update(text.trim().as_bytes());
        *hasher.finalize().as_bytes()
    }

    pub fn get(&self, provider: &str, from: &str, to: &str, text: &str) -> Option<(String, String)> {
        let k = Self::key(provider, from, to, text);
        if let Some(hit) = self.l1.lock().get(&k).cloned() {
            return Some(hit);
        }
        if let Some(hit) = self.db.cache_get(&k) {
            self.l1.lock().put(k, hit.clone());
            return Some(hit);
        }
        None
    }

    pub fn put(&self, provider: &str, from: &str, to: &str, text: &str, translated: &str) {
        let k = Self::key(provider, from, to, text);
        self.l1.lock().put(k, (translated.to_string(), provider.to_string()));
        self.db.cache_put(&k, provider, from, to, translated);
    }

    pub fn clear(&self) -> Result<(), String> {
        self.l1.lock().clear();
        self.db.clear_cache()
    }

    pub fn trim_l1(&self, max_entries: usize) {
        let mut l1 = self.l1.lock();
        if max_entries == 0 {
            l1.clear();
            return;
        }
        while l1.len() > max_entries {
            if l1.pop_lru().is_none() {
                break;
            }
        }
    }
}
