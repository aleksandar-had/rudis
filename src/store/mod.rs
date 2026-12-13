mod glob;
mod hash_ops;
mod list_ops;
mod set_ops;
mod skiplist;
mod string_ops;
mod ttl_ops;
mod zset_ops;

pub mod value;

pub use value::StoredValue;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

use value::DataType;

/// Thread-safe key-value store backed by an async read-write lock.
#[derive(Debug, Clone)]
pub struct Store {
    pub(crate) data: Arc<RwLock<HashMap<String, StoredValue>>>,
}

impl Store {
    /// Creates an empty store.
    pub fn new() -> Self {
        Self {
            data: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Spawns the background task that runs active expiration every 100ms.
    pub fn start_active_expiration(store: Store) -> tokio::task::JoinHandle<()> {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(100));
            loop {
                interval.tick().await;
                store.expire_random_keys().await;
            }
        })
    }

    /// Samples up to 20 keys per cycle and deletes expired entries, repeating
    /// while at least 25% of the sampled keys were expired.
    async fn expire_random_keys(&self) {
        const SAMPLE_SIZE: usize = 20;
        const EXPIRY_THRESHOLD: f64 = 0.25;

        loop {
            let keys_to_check: Vec<String> = {
                let read_guard = self.data.read().await;
                if read_guard.is_empty() {
                    return;
                }
                read_guard.keys().take(SAMPLE_SIZE).cloned().collect()
            };

            if keys_to_check.is_empty() {
                return;
            }

            let mut expired_count = 0;
            let mut expired_keys = Vec::new();

            {
                let read_guard = self.data.read().await;
                for key in &keys_to_check {
                    if let Some(value) = read_guard.get(key)
                        && value.is_expired()
                    {
                        expired_keys.push(key.clone());
                        expired_count += 1;
                    }
                }
            }

            if !expired_keys.is_empty() {
                let mut write_guard = self.data.write().await;
                for key in expired_keys {
                    write_guard.remove(&key);
                }
            }

            let ratio = expired_count as f64 / keys_to_check.len() as f64;
            if ratio < EXPIRY_THRESHOLD {
                return;
            }
        }
    }

    /// Reads a live (non-expired) value under a read lock, lazily deleting it if expired.
    pub(super) async fn read_live<T>(
        &self,
        key: &str,
        f: impl FnOnce(&StoredValue) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        let read_guard = self.data.read().await;
        let Some(stored) = read_guard.get(key) else {
            return Ok(None);
        };

        if stored.is_expired() {
            // Drop the read lock before taking the write lock to avoid deadlocking the task.
            drop(read_guard);
            self.data.write().await.remove(key);
            return Ok(None);
        }

        f(stored).map(Some)
    }
}

/// Returns a mutable reference to `key` if it exists and is not expired,
/// removing it first if expired.
pub(super) fn get_live_mut<'a>(
    map: &'a mut HashMap<String, StoredValue>,
    key: &str,
) -> Option<&'a mut StoredValue> {
    if map.get(key).is_some_and(|v| v.is_expired()) {
        map.remove(key);
        return None;
    }
    map.get_mut(key)
}

/// Returns a mutable reference to `key`, inserting `init()` if missing or expired.
pub(super) fn get_or_insert_live(
    map: &mut HashMap<String, StoredValue>,
    key: String,
    init: impl FnOnce() -> DataType,
) -> &mut StoredValue {
    if map.get(&key).is_some_and(|v| v.is_expired()) {
        map.remove(&key);
    }
    map.entry(key).or_insert_with(|| StoredValue::new(init()))
}

/// Normalizes a Redis-style inclusive index range to bounded `usize` indices.
/// Returns `None` if `len == 0` or the normalized range is empty.
pub(super) fn normalize_range(start: i64, stop: i64, len: usize) -> Option<(usize, usize)> {
    if len == 0 {
        return None;
    }

    let len = len as i64;
    let start = if start < 0 {
        len.saturating_add(start).max(0)
    } else {
        start
    };
    // Unlike `start`, a negative `stop` past index 0 stays negative so `0 -5` is empty.
    let stop = if stop < 0 {
        len.saturating_add(stop)
    } else {
        stop.min(len - 1)
    };

    if stop < 0 || start > stop || start >= len {
        return None;
    }

    Some((start as usize, stop as usize))
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}
