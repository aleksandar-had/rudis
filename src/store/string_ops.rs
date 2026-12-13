use std::time::{Duration, Instant};

use super::Store;
use super::value::{DataType, StoredValue};

impl Store {
    /// Returns the string value of `key`, or `None` if missing or expired.
    /// Returns a WRONGTYPE error if `key` holds a non-string value.
    pub async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        self.read_live(key, |stored| Ok(stored.expect_string()?.to_vec()))
            .await
    }

    /// Sets `key` to `value`, overwriting any existing entry and clearing its TTL.
    pub async fn set(&self, key: String, value: Vec<u8>) {
        let stored = StoredValue::new(DataType::String(value));
        self.data.write().await.insert(key, stored);
    }

    /// Sets `key` to `value` with a TTL of `seconds`, overwriting any existing entry.
    /// Returns `Err` if `seconds` overflows `Instant`.
    pub async fn set_ex(&self, key: String, value: Vec<u8>, seconds: u64) -> Result<(), String> {
        let stored =
            StoredValue::with_expiry(DataType::String(value), Duration::from_secs(seconds))?;
        self.data.write().await.insert(key, stored);
        Ok(())
    }

    /// Sets `key` to `value` only if it does not exist or is expired.
    /// Returns `true` if set, `false` if a live key already exists (any type).
    pub async fn set_nx(&self, key: String, value: Vec<u8>) -> bool {
        let mut write_guard = self.data.write().await;

        if let Some(existing) = write_guard.get(&key)
            && !existing.is_expired()
        {
            return false;
        }

        write_guard.insert(key, StoredValue::new(DataType::String(value)));
        true
    }

    /// Deletes `keys` of any type and returns the count of removed entries.
    pub async fn del(&self, keys: &[String]) -> i64 {
        let mut write_guard = self.data.write().await;
        let mut deleted = 0;
        for key in keys {
            if write_guard.remove(key).is_some() {
                deleted += 1;
            }
        }
        deleted
    }

    /// Increments the integer stored at `key` by `1` and returns the new value.
    pub async fn incr(&self, key: &str) -> Result<i64, String> {
        self.incr_by(key, 1).await
    }

    /// Decrements the integer stored at `key` by `1` and returns the new value.
    pub async fn decr(&self, key: &str) -> Result<i64, String> {
        self.incr_by(key, -1).await
    }

    /// Increments the integer at `key` by `delta`, preserving any existing TTL.
    /// Returns an error on WRONGTYPE, non-integer values, or 64-bit overflow.
    pub async fn incr_by(&self, key: &str, delta: i64) -> Result<i64, String> {
        self.apply_delta(key, i128::from(delta)).await
    }

    /// Decrements the integer at `key` by `delta`, preserving any existing TTL.
    /// Returns an error on WRONGTYPE, non-integer values, or 64-bit overflow.
    pub async fn decr_by(&self, key: &str, delta: i64) -> Result<i64, String> {
        self.apply_delta(key, -i128::from(delta)).await
    }

    /// Applies a signed `i128` delta so negating `i64::MIN` cannot overflow before checking bounds.
    async fn apply_delta(&self, key: &str, delta: i128) -> Result<i64, String> {
        let mut write_guard = self.data.write().await;

        let (current, expiration): (i64, Option<Instant>) = if let Some(value) =
            write_guard.get(key)
        {
            if value.is_expired() {
                (0, None)
            } else {
                let bytes = value.expect_string()?;
                let s = std::str::from_utf8(bytes)
                    .map_err(|_| "ERR value is not an integer or out of range".to_string())?;
                (
                    s.parse::<i64>()
                        .map_err(|_| "ERR value is not an integer or out of range".to_string())?,
                    value.expires_at,
                )
            }
        } else {
            (0, None)
        };

        let new_value = i64::try_from(i128::from(current) + delta)
            .map_err(|_| "ERR increment or decrement would overflow".to_string())?;

        write_guard.insert(
            key.to_string(),
            StoredValue {
                data: DataType::String(new_value.to_string().into_bytes()),
                expires_at: expiration,
            },
        );

        Ok(new_value)
    }

    /// Returns values for `keys` in order, yielding `None` for missing or expired entries.
    /// Returns a WRONGTYPE error if any live key holds a non-string value.
    pub async fn mget(&self, keys: &[String]) -> Result<Vec<Option<Vec<u8>>>, String> {
        let read_guard = self.data.read().await;
        let mut results = Vec::with_capacity(keys.len());
        let mut expired_keys = Vec::new();

        for key in keys {
            if let Some(value) = read_guard.get(key) {
                if value.is_expired() {
                    expired_keys.push(key.clone());
                    results.push(None);
                } else {
                    let bytes = value.expect_string()?;
                    results.push(Some(bytes.to_vec()));
                }
            } else {
                results.push(None);
            }
        }

        // Release the read lock before taking the write lock to delete expired keys.
        drop(read_guard);

        if !expired_keys.is_empty() {
            let mut write_guard = self.data.write().await;
            for key in expired_keys {
                write_guard.remove(&key);
            }
        }

        Ok(results)
    }

    /// Sets multiple key-value pairs, overwriting any existing entries and clearing TTLs.
    pub async fn mset(&self, pairs: Vec<(String, Vec<u8>)>) {
        let mut write_guard = self.data.write().await;
        for (key, value) in pairs {
            write_guard.insert(key, StoredValue::new(DataType::String(value)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Store;

    #[tokio::test]
    async fn test_get_set() {
        let store = Store::new();
        store.set("key1".to_string(), b"value1".to_vec()).await;
        assert_eq!(store.get("key1").await, Ok(Some(b"value1".to_vec())));
    }

    #[tokio::test]
    async fn test_get_nonexistent() {
        let store = Store::new();
        assert_eq!(store.get("nonexistent").await, Ok(None));
    }

    #[tokio::test]
    async fn test_del() {
        let store = Store::new();
        store.set("key1".to_string(), b"value1".to_vec()).await;
        store.set("key2".to_string(), b"value2".to_vec()).await;

        let deleted = store.del(&["key1".to_string(), "key3".to_string()]).await;
        assert_eq!(deleted, 1);
        assert_eq!(store.get("key1").await, Ok(None));
        assert_eq!(store.get("key2").await, Ok(Some(b"value2".to_vec())));
    }

    #[tokio::test]
    async fn test_set_nx() {
        let store = Store::new();

        assert!(store.set_nx("key1".to_string(), b"value1".to_vec()).await);
        assert!(!store.set_nx("key1".to_string(), b"value2".to_vec()).await);
        assert_eq!(store.get("key1").await, Ok(Some(b"value1".to_vec())));
    }

    #[tokio::test]
    async fn test_incr_new_key() {
        let store = Store::new();
        assert_eq!(store.incr("counter").await, Ok(1));
        assert_eq!(store.incr("counter").await, Ok(2));
    }

    #[tokio::test]
    async fn test_incr_existing_key() {
        let store = Store::new();
        store.set("counter".to_string(), b"10".to_vec()).await;
        assert_eq!(store.incr("counter").await, Ok(11));
    }

    #[tokio::test]
    async fn test_incr_invalid_value() {
        let store = Store::new();
        store.set("key".to_string(), b"not a number".to_vec()).await;
        assert!(store.incr("key").await.is_err());
    }

    #[tokio::test]
    async fn test_decr() {
        let store = Store::new();
        store.set("counter".to_string(), b"10".to_vec()).await;
        assert_eq!(store.decr("counter").await, Ok(9));
    }

    #[tokio::test]
    async fn test_incr_by() {
        let store = Store::new();
        store.set("counter".to_string(), b"10".to_vec()).await;
        assert_eq!(store.incr_by("counter", 5).await, Ok(15));
        assert_eq!(store.incr_by("counter", -3).await, Ok(12));
    }

    #[tokio::test]
    async fn test_mget_mset() {
        let store = Store::new();

        store
            .mset(vec![
                ("key1".to_string(), b"value1".to_vec()),
                ("key2".to_string(), b"value2".to_vec()),
            ])
            .await;

        let results = store
            .mget(&["key1".to_string(), "key2".to_string(), "key3".to_string()])
            .await;
        assert_eq!(
            results,
            Ok(vec![
                Some(b"value1".to_vec()),
                Some(b"value2".to_vec()),
                None,
            ])
        );
    }

    #[tokio::test]
    async fn test_set_ex_expiry() {
        let store = Store::new();

        store
            .set_ex("key".to_string(), b"value".to_vec(), 1)
            .await
            .unwrap();
        assert_eq!(store.get("key").await, Ok(Some(b"value".to_vec())));

        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        assert_eq!(store.get("key").await, Ok(None));
    }

    #[tokio::test]
    async fn test_get_wrongtype_on_list() {
        use super::super::value::DataType;
        use super::super::value::StoredValue;
        use std::collections::VecDeque;

        let store = Store::new();
        store.data.write().await.insert(
            "mylist".to_string(),
            StoredValue::new(DataType::List(VecDeque::from(vec![b"a".to_vec()]))),
        );

        let result = store.get("mylist").await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("WRONGTYPE"));
    }

    #[tokio::test]
    async fn test_incr_by_preserves_ttl_on_live_key() {
        let store = Store::new();
        store
            .set_ex("counter".to_string(), b"10".to_vec(), 30)
            .await
            .unwrap();

        assert_eq!(store.incr_by("counter", 5).await, Ok(15));
        let ttl = store.ttl("counter").await;
        assert!((28..=30).contains(&ttl));
    }

    #[tokio::test]
    async fn test_incr_by_clears_ttl_on_expired_key() {
        use super::super::value::{DataType, StoredValue};
        use std::time::Duration;

        let store = Store::new();
        store.data.write().await.insert(
            "counter".to_string(),
            StoredValue::with_expiry(DataType::String(b"10".to_vec()), Duration::from_millis(1))
                .unwrap(),
        );
        tokio::time::sleep(Duration::from_millis(10)).await;

        assert_eq!(store.incr_by("counter", 5).await, Ok(5));
        assert_eq!(store.ttl("counter").await, -1);
    }

    #[tokio::test]
    async fn test_set_ex_overflow_returns_error() {
        let store = Store::new();
        let result = store
            .set_ex("key".to_string(), b"value".to_vec(), i64::MAX as u64)
            .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_decr_by_min_overflow_on_zero_and_missing() {
        let store = Store::new();

        let missing = store.decr_by("missing", i64::MIN).await;
        assert_eq!(
            missing,
            Err("ERR increment or decrement would overflow".to_string())
        );

        store.set("zero".to_string(), b"0".to_vec()).await;
        let zero = store.decr_by("zero", i64::MIN).await;
        assert_eq!(
            zero,
            Err("ERR increment or decrement would overflow".to_string())
        );
    }

    #[tokio::test]
    async fn test_decr_by_min_on_minus_one_returns_max() {
        let store = Store::new();
        store.set("counter".to_string(), b"-1".to_vec()).await;
        assert_eq!(store.decr_by("counter", i64::MIN).await, Ok(i64::MAX));
    }
}
