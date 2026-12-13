use super::{Store, StoredValue, skiplist::SkipList};
use crate::store::value::DataType;
use std::collections::HashMap;

#[derive(Debug, Default, Clone)]
pub struct ZSet {
    member_score_map: HashMap<Vec<u8>, f64>,
    skiplist: SkipList,
}

impl Store {
    pub async fn zadd(&self, key: String, entries: Vec<(f64, Vec<u8>)>) -> Result<i64, String> {
        let mut write_guard = self.data.write().await;

        if let Some(existing) = write_guard.get(&key)
            && existing.is_expired()
        {
            write_guard.remove(&key);
        }

        let stored = write_guard
            .entry(key)
            .or_insert_with(|| StoredValue::new(DataType::ZSet(ZSet::new())));

        let zset: &mut ZSet = stored.expect_zset_mut()?;
        let mut added: i64 = 0;

        for (score, member) in entries {
            added += if zset.add(score, member) { 1 } else { 0 };
        }

        Ok(added)
    }

    pub async fn zrem(&self, key: &str, members: Vec<Vec<u8>>) -> Result<i64, String> {
        let mut write_guard = self.data.write().await;

        if let Some(stored) = write_guard.get_mut(key) {
            if stored.is_expired() {
                write_guard.remove(key);
                return Ok(0);
            }

            let zset = stored.expect_zset_mut()?;

            let mut removed = 0;
            for member in &members {
                if zset.remove(member) {
                    removed += 1;
                }
            }

            if zset.is_empty() {
                write_guard.remove(key);
            }

            Ok(removed)
        } else {
            Ok(0)
        }
    }

    pub async fn zscore(&self, key: &str, member: &[u8]) -> Result<Option<f64>, String> {
        let read_guard = self.data.read().await;

        if let Some(stored) = read_guard.get(key) {
            if stored.is_expired() {
                drop(read_guard);
                self.data.write().await.remove(key);
                return Ok(None);
            }

            let zset = stored.expect_zset()?;
            return Ok(zset.score(member));
        }

        Ok(None)
    }

    pub async fn zcard(&self, key: &str) -> Result<i64, String> {
        let read_guard = self.data.read().await;

        if let Some(stored) = read_guard.get(key) {
            if stored.is_expired() {
                drop(read_guard);
                self.data.write().await.remove(key);
                return Ok(0);
            }

            let zset = stored.expect_zset()?;
            return Ok(zset.len() as i64);
        }

        Ok(0)
    }

    pub async fn zrank(&self, key: &str, member: &[u8]) -> Result<Option<i64>, String> {
        let read_guard = self.data.read().await;

        if let Some(stored) = read_guard.get(key) {
            if stored.is_expired() {
                drop(read_guard);
                self.data.write().await.remove(key);
                return Ok(None);
            }

            let zset = stored.expect_zset()?;
            return Ok(zset.rank(member).map(|r| r as i64));
        }

        Ok(None)
    }

    pub async fn zrange(&self, key: &str, start: i64, stop: i64) -> Result<Vec<Vec<u8>>, String> {
        let read_guard = self.data.read().await;

        if let Some(stored) = read_guard.get(key) {
            if stored.is_expired() {
                drop(read_guard);
                self.data.write().await.remove(key);
                return Ok(vec![]);
            }

            let zset = stored.expect_zset()?;
            let zset_len = zset.len();

            // Normalize negative start and stop
            let mut normalized_start = if start < 0 {
                i64::saturating_add(zset_len as i64, start)
            } else {
                start
            };
            let mut normalized_stop = if stop < 0 {
                i64::saturating_add(zset_len as i64, stop)
            } else {
                stop
            };

            // Clamp start and stop
            normalized_start = if normalized_start < 0 {
                0
            } else {
                normalized_start
            };

            if normalized_stop < 0
                || normalized_start > normalized_stop
                || normalized_start >= zset_len as i64
            {
                return Ok(vec![]);
            }

            normalized_stop = if normalized_stop >= zset_len as i64 {
                zset_len as i64 - 1
            } else {
                normalized_stop
            };

            return Ok(zset
                .range_by_rank(normalized_start as usize, normalized_stop as usize)
                .into_iter()
                .map(|v| v.to_owned())
                .collect());
        }

        Ok(vec![])
    }
}

impl ZSet {
    pub fn new() -> Self {
        ZSet {
            member_score_map: HashMap::new(),
            skiplist: SkipList::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.skiplist.len()
    }

    pub fn is_empty(&self) -> bool {
        self.skiplist.is_empty()
    }

    pub fn add(&mut self, score: f64, member: Vec<u8>) -> bool {
        let normalized_score = if score == -0.0 { 0.0 } else { score };

        if let Some(old_score_ref) = self.member_score_map.get_mut(&member) {
            if *old_score_ref == normalized_score {
                return false;
            }
            let old_score = *old_score_ref;
            let removed = self.skiplist.remove(old_score, &member);
            debug_assert!(removed);

            *old_score_ref = normalized_score;
            self.skiplist.insert(normalized_score, member);
            return false;
        }

        self.member_score_map
            .insert(member.clone(), normalized_score);
        self.skiplist.insert(normalized_score, member);

        true
    }

    pub fn remove(&mut self, member: &[u8]) -> bool {
        if let Some(score) = self.member_score_map.remove(member) {
            return self.skiplist.remove(score, member);
        }
        false
    }

    pub fn score(&self, member: &[u8]) -> Option<f64> {
        self.member_score_map.get(member).copied()
    }

    pub fn rank(&self, member: &[u8]) -> Option<usize> {
        let score: &f64 = self.member_score_map.get(member)?;
        self.skiplist.rank(*score, member)
    }

    pub fn range_by_rank(&self, start: usize, stop: usize) -> Vec<&[u8]> {
        self.skiplist.range_by_rank(start, stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::value::{DataType, StoredValue, WRONGTYPE_ERR};

    #[test]
    fn new_and_default_start_empty() {
        let zset = ZSet::default();
        assert!(zset.is_empty());
        assert_eq!(zset.len(), 0);
        assert_eq!(zset.score(b"alice"), None);
        assert_eq!(zset.rank(b"alice"), None);
        assert!(zset.range_by_rank(0, 5).is_empty());
    }

    #[test]
    fn add_new_members_orders_by_score_and_member_ties() {
        let mut zset = ZSet::new();

        assert!(zset.add(20.0, b"bob".to_vec()));
        assert!(zset.add(10.0, b"carol".to_vec()));
        assert!(zset.add(10.0, b"alice".to_vec()));

        assert_eq!(zset.len(), 3);
        assert!(!zset.is_empty());

        assert_eq!(zset.score(b"alice"), Some(10.0));
        assert_eq!(zset.score(b"carol"), Some(10.0));
        assert_eq!(zset.score(b"bob"), Some(20.0));
        assert_eq!(zset.score(b"missing"), None);

        assert_eq!(zset.rank(b"alice"), Some(0));
        assert_eq!(zset.rank(b"carol"), Some(1));
        assert_eq!(zset.rank(b"bob"), Some(2));
        assert_eq!(zset.rank(b"missing"), None);

        assert_eq!(
            zset.range_by_rank(0, 2),
            vec![b"alice".as_slice(), b"carol".as_slice(), b"bob".as_slice()]
        );
    }

    #[test]
    fn add_existing_member_with_same_score_returns_false() {
        let mut zset = ZSet::new();
        assert!(zset.add(15.0, b"alice".to_vec()));
        assert!(!zset.add(15.0, b"alice".to_vec()));

        assert_eq!(zset.len(), 1);
        assert_eq!(zset.score(b"alice"), Some(15.0));
        assert_eq!(zset.rank(b"alice"), Some(0));
    }

    #[test]
    fn add_existing_member_with_new_score_reorders_and_returns_false() {
        let mut zset = ZSet::new();
        assert!(zset.add(10.0, b"alice".to_vec()));
        assert!(zset.add(20.0, b"bob".to_vec()));
        assert!(zset.add(30.0, b"carol".to_vec()));

        // Promote "alice" from lowest (10.0) to highest (40.0): update returns false.
        assert!(!zset.add(40.0, b"alice".to_vec()));
        assert_eq!(zset.len(), 3);
        assert_eq!(zset.score(b"alice"), Some(40.0));
        assert_eq!(zset.rank(b"bob"), Some(0));
        assert_eq!(zset.rank(b"carol"), Some(1));
        assert_eq!(zset.rank(b"alice"), Some(2));
        assert_eq!(
            zset.range_by_rank(0, 2),
            vec![b"bob".as_slice(), b"carol".as_slice(), b"alice".as_slice()]
        );

        // Move "carol" to the front (5.0).
        assert!(!zset.add(5.0, b"carol".to_vec()));
        assert_eq!(zset.len(), 3);
        assert_eq!(zset.score(b"carol"), Some(5.0));
        assert_eq!(zset.rank(b"carol"), Some(0));
        assert_eq!(zset.rank(b"bob"), Some(1));
        assert_eq!(zset.rank(b"alice"), Some(2));
    }

    #[test]
    fn negative_zero_is_normalized_in_map_and_skiplist() {
        let mut zset = ZSet::new();

        assert!(zset.add(-0.0, b"b".to_vec()));
        let stored_b = zset.score(b"b").unwrap();
        assert_eq!(stored_b, 0.0);
        assert!(
            stored_b.is_sign_positive(),
            "map should store +0.0, not -0.0"
        );

        // Re-adding with +0.0 or -0.0 must be treated as unchanged and return false.
        assert!(!zset.add(0.0, b"b".to_vec()));
        assert!(!zset.add(-0.0, b"b".to_vec()));

        // Updating an existing non-zero score to -0.0 must also store +0.0 in the map.
        assert!(zset.add(5.0, b"a".to_vec()));
        assert!(!zset.add(-0.0, b"a".to_vec()));
        let stored_a = zset.score(b"a").unwrap();
        assert!(
            stored_a.is_sign_positive(),
            "updated score should store +0.0, not -0.0"
        );
        assert_eq!(
            zset.range_by_rank(0, 1),
            vec![b"a".as_slice(), b"b".as_slice()]
        );
    }

    #[test]
    fn stored_value_expect_zset_enforces_wrongtype() {
        let mut zset_val = StoredValue::new(DataType::ZSet(ZSet::new()));
        assert!(zset_val.expect_zset().is_ok());
        zset_val.expect_zset_mut().unwrap().add(1.0, b"m".to_vec());
        assert_eq!(zset_val.expect_zset().unwrap().len(), 1);
        assert_eq!(zset_val.expect_string().unwrap_err(), WRONGTYPE_ERR);

        let mut str_val = StoredValue::new(DataType::String(b"hello".to_vec()));
        assert_eq!(str_val.expect_zset().unwrap_err(), WRONGTYPE_ERR);
        assert_eq!(str_val.expect_zset_mut().unwrap_err(), WRONGTYPE_ERR);
    }

    #[tokio::test]
    async fn store_zadd_counts_only_new_members_and_handles_batch_updates() {
        let store = Store::new();

        // "alice" appears twice in one ZADD batch: counted once as new, final score is 30.0.
        let added = store
            .zadd(
                "leaderboard".to_string(),
                vec![
                    (20.0, b"bob".to_vec()),
                    (10.0, b"alice".to_vec()),
                    (30.0, b"alice".to_vec()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(added, 2);
        assert_eq!(store.zcard("leaderboard").await.unwrap(), 2);
        assert_eq!(
            store.zscore("leaderboard", b"alice").await.unwrap(),
            Some(30.0)
        );

        // Second call: update "bob" (25.0), keep "alice" (30.0), add "carol" (15.0) -> 1 new.
        let added_second = store
            .zadd(
                "leaderboard".to_string(),
                vec![
                    (25.0, b"bob".to_vec()),
                    (30.0, b"alice".to_vec()),
                    (15.0, b"carol".to_vec()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(added_second, 1);
        assert_eq!(store.zcard("leaderboard").await.unwrap(), 3);
        assert_eq!(store.zrank("leaderboard", b"carol").await.unwrap(), Some(0));
        assert_eq!(store.zrank("leaderboard", b"bob").await.unwrap(), Some(1));
        assert_eq!(store.zrank("leaderboard", b"alice").await.unwrap(), Some(2));
    }

    #[tokio::test]
    async fn store_missing_keys_and_missing_members_return_empty_defaults() {
        let store = Store::new();

        assert_eq!(store.zcard("missing").await.unwrap(), 0);
        assert_eq!(store.zscore("missing", b"a").await.unwrap(), None);
        assert_eq!(store.zrank("missing", b"a").await.unwrap(), None);
        assert!(store.zrange("missing", 0, -1).await.unwrap().is_empty());

        store
            .zadd("z".to_string(), vec![(1.0, b"a".to_vec())])
            .await
            .unwrap();
        assert_eq!(store.zscore("z", b"nope").await.unwrap(), None);
        assert_eq!(store.zrank("z", b"nope").await.unwrap(), None);
    }

    #[tokio::test]
    async fn store_zrange_handles_positive_negative_and_out_of_bounds_indices() {
        let store = Store::new();
        store
            .zadd(
                "z".to_string(),
                vec![
                    (1.0, b"a".to_vec()),
                    (2.0, b"b".to_vec()),
                    (3.0, b"c".to_vec()),
                    (4.0, b"d".to_vec()),
                ],
            )
            .await
            .unwrap();

        assert_eq!(
            store.zrange("z", 0, -1).await.unwrap(),
            vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec(), b"d".to_vec()]
        );
        assert_eq!(
            store.zrange("z", 1, 2).await.unwrap(),
            vec![b"b".to_vec(), b"c".to_vec()]
        );
        assert_eq!(
            store.zrange("z", -2, -1).await.unwrap(),
            vec![b"c".to_vec(), b"d".to_vec()]
        );
        assert_eq!(
            store.zrange("z", -100, 1).await.unwrap(),
            vec![b"a".to_vec(), b"b".to_vec()]
        );
        assert_eq!(
            store.zrange("z", 2, 100).await.unwrap(),
            vec![b"c".to_vec(), b"d".to_vec()]
        );

        // Negative stop resolving before index 0 must return empty, NOT [first_elem].
        assert!(store.zrange("z", 0, -10).await.unwrap().is_empty());
        assert!(store.zrange("z", -10, -5).await.unwrap().is_empty());
        assert!(store.zrange("z", 3, 1).await.unwrap().is_empty());
        assert!(store.zrange("z", 10, 20).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn store_zset_ops_enforce_wrongtype_without_overwriting_existing_key() {
        let store = Store::new();
        store.set("str_key".to_string(), b"hello".to_vec()).await;

        assert_eq!(
            store
                .zadd("str_key".to_string(), vec![(1.0, b"a".to_vec())])
                .await
                .unwrap_err(),
            WRONGTYPE_ERR
        );
        assert_eq!(
            store.zscore("str_key", b"a").await.unwrap_err(),
            WRONGTYPE_ERR
        );
        assert_eq!(store.zcard("str_key").await.unwrap_err(), WRONGTYPE_ERR);
        assert_eq!(
            store.zrank("str_key", b"a").await.unwrap_err(),
            WRONGTYPE_ERR
        );
        assert_eq!(
            store.zrange("str_key", 0, -1).await.unwrap_err(),
            WRONGTYPE_ERR
        );

        // Ensure failed ZADD did not clobber the existing String value.
        assert_eq!(store.get("str_key").await.unwrap(), Some(b"hello".to_vec()));

        // Cross-check: String GET against a ZSet key also returns WRONGTYPE.
        store
            .zadd("z_key".to_string(), vec![(1.0, b"a".to_vec())])
            .await
            .unwrap();
        assert_eq!(store.get("z_key").await.unwrap_err(), WRONGTYPE_ERR);
    }

    #[tokio::test]
    async fn store_zset_ops_lazily_expire_stale_keys() {
        use std::time::Duration;

        let store = Store::new();
        let mut zset = ZSet::new();
        zset.add(10.0, b"alice".to_vec());

        store.data.write().await.insert(
            "expiring_zset".to_string(),
            StoredValue::with_expiry(DataType::ZSet(zset), Duration::from_millis(1)),
        );
        store.data.write().await.insert(
            "expiring_str".to_string(),
            StoredValue::with_expiry(
                DataType::String(b"stale".to_vec()),
                Duration::from_millis(1),
            ),
        );

        tokio::time::sleep(Duration::from_millis(10)).await;

        assert_eq!(store.zscore("expiring_zset", b"alice").await.unwrap(), None);
        assert!(!store.data.read().await.contains_key("expiring_zset"));

        // ZADD on an expired String key should clear it and succeed instead of WRONGTYPE.
        assert_eq!(
            store
                .zadd("expiring_str".to_string(), vec![(5.0, b"fresh".to_vec())])
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            store.zscore("expiring_str", b"fresh").await.unwrap(),
            Some(5.0)
        );
    }

    #[tokio::test]
    async fn store_zrem_removes_members_and_auto_deletes_empty_zset() {
        let store = Store::new();

        assert_eq!(store.zrem("missing", vec![b"a".to_vec()]).await.unwrap(), 0);

        store
            .zadd(
                "z".to_string(),
                vec![
                    (10.0, b"a".to_vec()),
                    (20.0, b"b".to_vec()),
                    (30.0, b"c".to_vec()),
                ],
            )
            .await
            .unwrap();

        // Remove one present + one absent member -> returns 1.
        assert_eq!(
            store
                .zrem("z", vec![b"b".to_vec(), b"ghost".to_vec()])
                .await
                .unwrap(),
            1
        );
        assert_eq!(store.zcard("z").await.unwrap(), 2);
        assert_eq!(store.zscore("z", b"b").await.unwrap(), None);
        assert_eq!(store.zrank("z", b"c").await.unwrap(), Some(1));

        // Remove remaining members -> key must be auto-deleted from Store.
        assert_eq!(
            store
                .zrem("z", vec![b"a".to_vec(), b"c".to_vec()])
                .await
                .unwrap(),
            2
        );
        assert!(!store.data.read().await.contains_key("z"));

        // Because the key was auto-deleted, SET or another type can now reuse "z",
        // and ZREM against a String key returns WRONGTYPE.
        store.set("z".to_string(), b"now_a_string".to_vec()).await;
        assert_eq!(
            store.zrem("z", vec![b"a".to_vec()]).await.unwrap_err(),
            WRONGTYPE_ERR
        );
    }
}
