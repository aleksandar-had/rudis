use std::collections::HashMap;

use super::value::DataType;
use super::{Store, get_live_mut, get_or_insert_live};

impl Store {
    /// Sets field-value `pairs` in the hash at `key`, creating it if missing or expired.
    /// Returns the number of newly added fields, or a WRONGTYPE error.
    pub async fn hset(&self, key: String, pairs: Vec<(Vec<u8>, Vec<u8>)>) -> Result<i64, String> {
        let mut write_guard = self.data.write().await;
        let stored = get_or_insert_live(&mut write_guard, key, || DataType::Hash(HashMap::new()));
        let hash = stored.expect_hash_mut()?;

        let mut added = 0;
        for (field, value) in pairs {
            if hash.insert(field, value).is_none() {
                added += 1;
            }
        }

        Ok(added)
    }

    /// Returns the value of `field` in the hash at `key`, or `None` if missing.
    pub async fn hget(&self, key: &str, field: &[u8]) -> Result<Option<Vec<u8>>, String> {
        Ok(self
            .read_live(key, |stored| Ok(stored.expect_hash()?.get(field).cloned()))
            .await?
            .flatten())
    }

    /// Removes `fields` from the hash at `key`, deleting `key` if the hash becomes empty.
    /// Returns the number of removed fields, or a WRONGTYPE error.
    pub async fn hdel(&self, key: &str, fields: Vec<Vec<u8>>) -> Result<i64, String> {
        let mut write_guard = self.data.write().await;
        let Some(stored) = get_live_mut(&mut write_guard, key) else {
            return Ok(0);
        };

        let hash = stored.expect_hash_mut()?;
        let mut removed = 0;
        for field in &fields {
            if hash.remove(field).is_some() {
                removed += 1;
            }
        }

        if hash.is_empty() {
            write_guard.remove(key);
        }

        Ok(removed)
    }

    /// Returns all field-value pairs in the hash at `key`, or an empty `Vec` if missing.
    pub async fn hgetall(&self, key: &str) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        Ok(self
            .read_live(key, |stored| {
                Ok(stored
                    .expect_hash()?
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect())
            })
            .await?
            .unwrap_or_default())
    }

    /// Returns the number of fields in the hash at `key`, or `0` if missing.
    pub async fn hlen(&self, key: &str) -> Result<i64, String> {
        Ok(self
            .read_live(key, |stored| Ok(stored.expect_hash()?.len() as i64))
            .await?
            .unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::super::Store;
    use super::super::value::WRONGTYPE_ERR;

    #[tokio::test]
    async fn test_hset_new_fields() {
        let store = Store::new();
        let result = store
            .hset(
                "hash".to_string(),
                vec![
                    (b"f1".to_vec(), b"v1".to_vec()),
                    (b"f2".to_vec(), b"v2".to_vec()),
                ],
            )
            .await;
        assert_eq!(result, Ok(2));
    }

    #[tokio::test]
    async fn test_hset_update_existing_field() {
        let store = Store::new();
        store
            .hset("hash".to_string(), vec![(b"f1".to_vec(), b"v1".to_vec())])
            .await
            .unwrap();

        // Update f1, add f2
        let result = store
            .hset(
                "hash".to_string(),
                vec![
                    (b"f1".to_vec(), b"updated".to_vec()),
                    (b"f2".to_vec(), b"v2".to_vec()),
                ],
            )
            .await;
        assert_eq!(result, Ok(1)); // Only f2 is new

        let value = store.hget("hash", b"f1").await.unwrap();
        assert_eq!(value, Some(b"updated".to_vec()));
    }

    #[tokio::test]
    async fn test_hget_existing_field() {
        let store = Store::new();
        store
            .hset("hash".to_string(), vec![(b"f1".to_vec(), b"v1".to_vec())])
            .await
            .unwrap();

        assert_eq!(store.hget("hash", b"f1").await, Ok(Some(b"v1".to_vec())));
    }

    #[tokio::test]
    async fn test_hget_nonexistent_field() {
        let store = Store::new();
        store
            .hset("hash".to_string(), vec![(b"f1".to_vec(), b"v1".to_vec())])
            .await
            .unwrap();

        assert_eq!(store.hget("hash", b"nonexistent").await, Ok(None));
    }

    #[tokio::test]
    async fn test_hget_nonexistent_key() {
        let store = Store::new();
        assert_eq!(store.hget("nonexistent", b"f1").await, Ok(None));
    }

    #[tokio::test]
    async fn test_hdel_existing_fields() {
        let store = Store::new();
        store
            .hset(
                "hash".to_string(),
                vec![
                    (b"f1".to_vec(), b"v1".to_vec()),
                    (b"f2".to_vec(), b"v2".to_vec()),
                    (b"f3".to_vec(), b"v3".to_vec()),
                ],
            )
            .await
            .unwrap();

        let result = store
            .hdel("hash", vec![b"f1".to_vec(), b"f3".to_vec()])
            .await;
        assert_eq!(result, Ok(2));

        assert_eq!(store.hget("hash", b"f1").await, Ok(None));
        assert_eq!(store.hget("hash", b"f2").await, Ok(Some(b"v2".to_vec())));
    }

    #[tokio::test]
    async fn test_hdel_nonexistent_fields() {
        let store = Store::new();
        store
            .hset("hash".to_string(), vec![(b"f1".to_vec(), b"v1".to_vec())])
            .await
            .unwrap();

        let result = store.hdel("hash", vec![b"nonexistent".to_vec()]).await;
        assert_eq!(result, Ok(0));
    }

    #[tokio::test]
    async fn test_hdel_nonexistent_key() {
        let store = Store::new();
        let result = store.hdel("nonexistent", vec![b"f1".to_vec()]).await;
        assert_eq!(result, Ok(0));
    }

    #[tokio::test]
    async fn test_hdel_auto_deletes_empty_hash() {
        let store = Store::new();
        store
            .hset("hash".to_string(), vec![(b"f1".to_vec(), b"v1".to_vec())])
            .await
            .unwrap();

        store.hdel("hash", vec![b"f1".to_vec()]).await.unwrap();

        let keys = store.keys("hash").await;
        assert!(keys.is_empty());
    }

    #[tokio::test]
    async fn test_hgetall() {
        let store = Store::new();
        store
            .hset(
                "hash".to_string(),
                vec![
                    (b"f1".to_vec(), b"v1".to_vec()),
                    (b"f2".to_vec(), b"v2".to_vec()),
                ],
            )
            .await
            .unwrap();

        let mut pairs = store.hgetall("hash").await.unwrap();
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            pairs,
            vec![
                (b"f1".to_vec(), b"v1".to_vec()),
                (b"f2".to_vec(), b"v2".to_vec()),
            ]
        );
    }

    #[tokio::test]
    async fn test_hgetall_nonexistent_key() {
        let store = Store::new();
        let pairs = store.hgetall("nonexistent").await.unwrap();
        assert!(pairs.is_empty());
    }

    #[tokio::test]
    async fn test_hlen() {
        let store = Store::new();
        store
            .hset(
                "hash".to_string(),
                vec![
                    (b"f1".to_vec(), b"v1".to_vec()),
                    (b"f2".to_vec(), b"v2".to_vec()),
                ],
            )
            .await
            .unwrap();

        assert_eq!(store.hlen("hash").await, Ok(2));
    }

    #[tokio::test]
    async fn test_hlen_nonexistent_key() {
        let store = Store::new();
        assert_eq!(store.hlen("nonexistent").await, Ok(0));
    }

    #[tokio::test]
    async fn test_hset_wrongtype_on_string() {
        let store = Store::new();
        store.set("mystring".to_string(), b"value".to_vec()).await;

        let result = store
            .hset(
                "mystring".to_string(),
                vec![(b"f1".to_vec(), b"v1".to_vec())],
            )
            .await;
        assert_eq!(result, Err(WRONGTYPE_ERR.to_string()));
    }

    #[tokio::test]
    async fn test_hget_wrongtype_on_string() {
        let store = Store::new();
        store.set("mystring".to_string(), b"value".to_vec()).await;

        let result = store.hget("mystring", b"f1").await;
        assert_eq!(result, Err(WRONGTYPE_ERR.to_string()));
    }
}
