use std::collections::VecDeque;

use super::value::DataType;
use super::{Store, get_live_mut, get_or_insert_live, normalize_range};

impl Store {
    /// Push elements to the head of a list. Creates the list if it doesn't exist.
    /// Returns the new length of the list or WRONGTYPE error.
    pub async fn lpush(&self, key: String, elements: Vec<Vec<u8>>) -> Result<i64, String> {
        let mut write_guard = self.data.write().await;
        let stored = get_or_insert_live(&mut write_guard, key, || DataType::List(VecDeque::new()));
        let list = stored.expect_list_mut()?;

        for elem in elements {
            list.push_front(elem);
        }

        Ok(list.len() as i64)
    }

    /// Push elements to the tail of a list. Creates the list if it doesn't exist.
    /// Returns the new length of the list or WRONGTYPE error.
    pub async fn rpush(&self, key: String, elements: Vec<Vec<u8>>) -> Result<i64, String> {
        let mut write_guard = self.data.write().await;
        let stored = get_or_insert_live(&mut write_guard, key, || DataType::List(VecDeque::new()));
        let list = stored.expect_list_mut()?;

        for elem in elements {
            list.push_back(elem);
        }

        Ok(list.len() as i64)
    }

    /// Remove and return the first element from a list.
    /// Returns None if the key doesn't exist. Auto-deletes empty lists.
    pub async fn lpop(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        let mut write_guard = self.data.write().await;
        let Some(stored) = get_live_mut(&mut write_guard, key) else {
            return Ok(None);
        };

        let list = stored.expect_list_mut()?;
        let result = list.pop_front();
        if list.is_empty() {
            write_guard.remove(key);
        }

        Ok(result)
    }

    /// Remove and return the last element from a list.
    /// Returns None if the key doesn't exist. Auto-deletes empty lists.
    pub async fn rpop(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        let mut write_guard = self.data.write().await;
        let Some(stored) = get_live_mut(&mut write_guard, key) else {
            return Ok(None);
        };

        let list = stored.expect_list_mut()?;
        let result = list.pop_back();
        if list.is_empty() {
            write_guard.remove(key);
        }

        Ok(result)
    }

    /// Get a range of elements from a list. Supports negative indices.
    /// Returns empty vec for non-existent keys or empty ranges.
    pub async fn lrange(&self, key: &str, start: i64, stop: i64) -> Result<Vec<Vec<u8>>, String> {
        let items = self
            .read_live(key, |stored| {
                let list = stored.expect_list()?;
                Ok(match normalize_range(start, stop, list.len()) {
                    Some((start, stop)) => list
                        .iter()
                        .skip(start)
                        .take(stop - start + 1)
                        .cloned()
                        .collect(),
                    None => Vec::new(),
                })
            })
            .await?;

        Ok(items.unwrap_or_default())
    }

    /// Get the length of a list. Returns 0 for non-existent keys.
    pub async fn llen(&self, key: &str) -> Result<i64, String> {
        Ok(self
            .read_live(key, |stored| Ok(stored.expect_list()?.len() as i64))
            .await?
            .unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::super::Store;
    use super::super::value::WRONGTYPE_ERR;

    #[tokio::test]
    async fn test_lpush_single() {
        let store = Store::new();
        let result = store.lpush("list".to_string(), vec![b"a".to_vec()]).await;
        assert_eq!(result, Ok(1));
    }

    #[tokio::test]
    async fn test_lpush_multiple() {
        let store = Store::new();
        // LPUSH mylist a b c → list is [c, b, a]
        let result = store
            .lpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await;
        assert_eq!(result, Ok(3));

        let items = store.lrange("list", 0, -1).await.unwrap();
        assert_eq!(items, vec![b"c".to_vec(), b"b".to_vec(), b"a".to_vec()]);
    }

    #[tokio::test]
    async fn test_rpush_single() {
        let store = Store::new();
        let result = store.rpush("list".to_string(), vec![b"a".to_vec()]).await;
        assert_eq!(result, Ok(1));
    }

    #[tokio::test]
    async fn test_rpush_multiple() {
        let store = Store::new();
        // RPUSH mylist a b c → list is [a, b, c]
        let result = store
            .rpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await;
        assert_eq!(result, Ok(3));

        let items = store.lrange("list", 0, -1).await.unwrap();
        assert_eq!(items, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()]);
    }

    #[tokio::test]
    async fn test_lpop_from_list() {
        let store = Store::new();
        store
            .rpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await
            .unwrap();

        assert_eq!(store.lpop("list").await, Ok(Some(b"a".to_vec())));
        assert_eq!(store.lpop("list").await, Ok(Some(b"b".to_vec())));
        assert_eq!(store.lpop("list").await, Ok(Some(b"c".to_vec())));
        assert_eq!(store.lpop("list").await, Ok(None)); // empty, key removed
    }

    #[tokio::test]
    async fn test_rpop_from_list() {
        let store = Store::new();
        store
            .rpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await
            .unwrap();

        assert_eq!(store.rpop("list").await, Ok(Some(b"c".to_vec())));
        assert_eq!(store.rpop("list").await, Ok(Some(b"b".to_vec())));
        assert_eq!(store.rpop("list").await, Ok(Some(b"a".to_vec())));
        assert_eq!(store.rpop("list").await, Ok(None));
    }

    #[tokio::test]
    async fn test_lpop_nonexistent_key() {
        let store = Store::new();
        assert_eq!(store.lpop("nonexistent").await, Ok(None));
    }

    #[tokio::test]
    async fn test_rpop_nonexistent_key() {
        let store = Store::new();
        assert_eq!(store.rpop("nonexistent").await, Ok(None));
    }

    #[tokio::test]
    async fn test_lrange_full() {
        let store = Store::new();
        store
            .rpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await
            .unwrap();

        let result = store.lrange("list", 0, -1).await;
        assert_eq!(
            result,
            Ok(vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()])
        );
    }

    #[tokio::test]
    async fn test_lrange_partial() {
        let store = Store::new();
        store
            .rpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await
            .unwrap();

        let result = store.lrange("list", 0, 1).await;
        assert_eq!(result, Ok(vec![b"a".to_vec(), b"b".to_vec()]));
    }

    #[tokio::test]
    async fn test_lrange_negative_indices() {
        let store = Store::new();
        store
            .rpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await
            .unwrap();

        // Last two elements
        let result = store.lrange("list", -2, -1).await;
        assert_eq!(result, Ok(vec![b"b".to_vec(), b"c".to_vec()]));
    }

    #[tokio::test]
    async fn test_lrange_out_of_bounds() {
        let store = Store::new();
        store
            .rpush("list".to_string(), vec![b"a".to_vec(), b"b".to_vec()])
            .await
            .unwrap();

        // Range extends beyond list - should clamp
        let result = store.lrange("list", 0, 100).await;
        assert_eq!(result, Ok(vec![b"a".to_vec(), b"b".to_vec()]));
    }

    #[tokio::test]
    async fn test_lrange_empty_range() {
        let store = Store::new();
        store
            .rpush("list".to_string(), vec![b"a".to_vec()])
            .await
            .unwrap();

        let result = store.lrange("list", 2, 1).await;
        assert_eq!(result, Ok(vec![]));
    }

    #[tokio::test]
    async fn test_lrange_nonexistent_key() {
        let store = Store::new();
        let result = store.lrange("nonexistent", 0, -1).await;
        assert_eq!(result, Ok(vec![]));
    }

    #[tokio::test]
    async fn test_llen() {
        let store = Store::new();
        store
            .rpush(
                "list".to_string(),
                vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()],
            )
            .await
            .unwrap();

        assert_eq!(store.llen("list").await, Ok(3));
    }

    #[tokio::test]
    async fn test_llen_nonexistent_key() {
        let store = Store::new();
        assert_eq!(store.llen("nonexistent").await, Ok(0));
    }

    #[tokio::test]
    async fn test_lpush_wrongtype_on_string() {
        let store = Store::new();
        store.set("mystring".to_string(), b"value".to_vec()).await;

        let result = store
            .lpush("mystring".to_string(), vec![b"a".to_vec()])
            .await;
        assert_eq!(result, Err(WRONGTYPE_ERR.to_string()));
    }

    #[tokio::test]
    async fn test_llen_wrongtype_on_string() {
        let store = Store::new();
        store.set("mystring".to_string(), b"value".to_vec()).await;

        let result = store.llen("mystring").await;
        assert_eq!(result, Err(WRONGTYPE_ERR.to_string()));
    }

    #[tokio::test]
    async fn test_auto_delete_empty_list_after_pop() {
        let store = Store::new();
        store
            .rpush("list".to_string(), vec![b"a".to_vec()])
            .await
            .unwrap();

        store.lpop("list").await.unwrap();

        // Key should no longer exist
        assert_eq!(store.llen("list").await, Ok(0));
        // KEYS should not return it
        let keys = store.keys("list").await;
        assert!(keys.is_empty());
    }

    #[test]
    fn test_normalize_range_negative_stop_before_start() {
        assert_eq!(super::super::normalize_range(0, -5, 3), None);
        assert_eq!(super::super::normalize_range(-10, -5, 3), None);
        assert_eq!(super::super::normalize_range(-10, -2, 3), Some((0, 1)));
    }
}
