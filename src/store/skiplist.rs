//! Arena-backed skip list ordered by `(score, member)`, modeled after Redis's `zskiplist`.
//!
//! Nodes live in a `Vec<Node>` and link to each other by `usize` indices instead of raw pointers
//! or `Rc<RefCell<_>>`, keeping `SkipList` `Send + Sync` with zero `unsafe`. Deleted node indices
//! go into `free_list` and are reused by later inserts so `nodes` does not keep growing after
//! removals.
//!
//! Treating `HEAD_IDX` (`0`) as 1-based position `0` and stored elements as `1..=len`, every
//! active link `u.levels[i]` maintains:
//! - `Some(v)` -> `span == pos(v) - pos(u)` (steps jumped to `v`, always `>= 1`)
//! - `None`    -> `span == len - pos(u)` (elements remaining after `u`, `>= 0`)
//!
//! Summing `span` along any active level `0..level` from `HEAD_IDX` to `None` equals `len`,
//! enabling `O(log N)` positional `rank` and `range_by_rank` queries.

// TODO(phase-4.5): Remove once `SkipList` is wired into `Store`.
#![allow(dead_code)]

use std::cmp::Ordering;

/// Maximum levels per node, matching Redis's `ZSKIPLIST_MAXLEVEL`.
const MAX_LEVEL: usize = 32;
/// Fixed arena index of the dummy sentinel header node allocated at initialization.
const HEAD_IDX: usize = 0;
/// Default non-zero 64-bit seed (`floor(2^64 / phi)`).
const PSEUDORNG: u64 = 0x9E37_79B9_7F4A_7C15;
/// Low-16-bit mask and threshold for a 25% promotion chance (`0x4000 / 0x10000 = 0.25`).
const LEVEL_PROMOTION_MASK: u64 = 0xFFFF;
const LEVEL_PROMOTION_THRESHOLD: u64 = 0x4000;

/// Outgoing link and step count at a single level of a node.
#[derive(Debug, Clone, Copy)]
struct Level {
    /// Arena index of the next node on this level, or `None` at the end of the level.
    forward: Option<usize>,
    /// Steps jumped to `forward` (or remaining elements after this node when `forward` is `None`).
    span: usize,
}

/// Skip list entry holding one `(score, member)` pair and its per-level forward links.
#[derive(Debug, Clone)]
struct Node {
    score: f64,
    /// Binary-safe member bytes (not required to be valid UTF-8).
    member: Vec<u8>,
    /// Forward links for levels `0..height`.
    levels: Vec<Level>,
}

/// Arena-backed skip list ordered by `(score, member)`.
#[derive(Debug, Clone)]
pub(crate) struct SkipList {
    /// Node storage; `nodes[HEAD_IDX]` (`0`) is always the dummy header node.
    nodes: Vec<Node>,
    /// Number of active levels (`1..=MAX_LEVEL`); valid level indices are `0..self.level`.
    level: usize,
    /// Indices in `nodes` freed by `remove` and available for reuse in `insert`.
    free_list: Vec<usize>,
    /// Number of active elements (excludes the header node and `free_list` slots).
    len: usize,
    /// Internal XorShift64 state (never `0`).
    rng_state: u64,
}

impl Level {
    fn new(forward: Option<usize>, span: usize) -> Self {
        Self { forward, span }
    }
}

impl Node {
    fn new(score: f64, member: Vec<u8>, levels: Vec<Level>) -> Self {
        Self {
            score,
            member,
            levels,
        }
    }

    /// Orders entries by `score` ascending, then by `member` bytes ascending on ties.
    /// Neither score may be `NaN`.
    fn cmp_entry(a_score: f64, a_member: &[u8], b_score: f64, b_member: &[u8]) -> Ordering {
        debug_assert!(!a_score.is_nan());
        debug_assert!(!b_score.is_nan());

        // `total_cmp` puts `-0.0` before `+0.0`, so map both to `0.0` first.
        if a_score == 0.0 { 0.0 } else { a_score }
            .total_cmp(if b_score == 0.0 { &0.0 } else { &b_score })
            .then_with(|| a_member.cmp(b_member))
    }
}

impl SkipList {
    /// Creates an empty skip list with the default PRNG seed.
    pub fn new() -> Self {
        Self::with_seed(PSEUDORNG)
    }

    /// Creates an empty skip list with a fixed PRNG `seed` (for deterministic tests).
    /// Falls back to [`PSEUDORNG`] when `seed == 0` since `0` gets XorShift stuck at `0`.
    pub fn with_seed(seed: u64) -> Self {
        let sentinel_levels: Vec<Level> = vec![Level::new(None, 0); MAX_LEVEL];
        let sentinel_node: Node = Node::new(0.0, vec![], sentinel_levels);

        Self {
            nodes: vec![sentinel_node],
            level: 1,
            free_list: vec![],
            len: 0,
            rng_state: if seed == 0 { PSEUDORNG } else { seed },
        }
    }

    /// Returns the number of active elements in `O(1)` time.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` if the skip list has no elements.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Lazily iterates over `(score, member)` pairs in ascending order along level `0`.
    pub fn iter_entries(&self) -> impl Iterator<Item = (f64, &[u8])> {
        std::iter::successors(self.nodes[HEAD_IDX].levels[0].forward, |&idx| {
            self.nodes[idx].levels[0].forward
        })
        .map(|idx| (self.nodes[idx].score, self.nodes[idx].member.as_slice()))
    }

    /// Collects all `(score, member)` pairs into a `Vec` in ascending order (`O(N)`).
    pub fn entries(&self) -> Vec<(f64, &[u8])> {
        self.iter_entries().collect()
    }

    /// Inserts `(score, member)` in `O(log N)` expected time.
    /// Assumes `(score, member)` is not already in the list, and `score` is not `NaN`.
    pub fn insert(&mut self, score: f64, member: Vec<u8>) {
        debug_assert!(!score.is_nan());

        let mut curr_idx = HEAD_IDX;
        let score = if score == 0.0 { 0.0 } else { score }; // Avoid storing -0.0
        let mut update: [usize; MAX_LEVEL] = [HEAD_IDX; MAX_LEVEL];
        let mut rank: [usize; MAX_LEVEL] = [0; MAX_LEVEL];

        // Step 1: Search from top level down to 0. On each level, record:
        //   - `update[lvl]`: index of the rightmost node smaller than `(score, member)`
        //   - `rank[lvl]`:   1-based position of `update[lvl]` from `HEAD_IDX`
        for search_lvl in (0..self.level).rev() {
            // Start from the position reached on the level above (`0` on the top level).
            rank[search_lvl] = if search_lvl == (self.level - 1) {
                0
            } else {
                rank[search_lvl + 1]
            };

            while let Some(next_idx) = self.nodes[curr_idx].levels[search_lvl].forward {
                let next_node: &Node = &self.nodes[next_idx];
                if Node::cmp_entry(next_node.score, &next_node.member, score, &member)
                    == Ordering::Less
                {
                    rank[search_lvl] += self.nodes[curr_idx].levels[search_lvl].span;
                    curr_idx = next_idx;
                } else {
                    break;
                }
            }

            update[search_lvl] = curr_idx;
        }

        // Step 2: Pick a random level count for the new node, and initialize any new top levels on `HEAD`.
        let new_node_level: usize = self.random_level();
        if new_node_level > self.level {
            for i in self.level..new_node_level {
                rank[i] = 0;
                update[i] = HEAD_IDX;
                // An unused header level spans all `self.len` existing elements before splicing.
                self.nodes[HEAD_IDX].levels[i].span = self.len;
            }

            self.level = new_node_level;
        }

        // Step 3: Reuse a freed slot from `free_list`, or append to `self.nodes`.
        let reused_free_idx: Option<usize> = self.free_list.pop();
        let new_idx: usize = reused_free_idx.unwrap_or(self.nodes.len());

        // Step 4: Link the new node into levels `0..new_node_level` and split each predecessor's old span.
        // The new node sits right after `update[0]` at 1-based position `rank[0] + 1`, so `old_span`
        // grows to `old_span + 1` and splits into:
        //   - `update[lvl]` -> `new_node`: `(rank[0] + 1) - rank[lvl]` = `(rank[0] - rank[lvl]) + 1`
        //   - `new_node`    -> `target`:   `old_span - (rank[0] - rank[lvl])`
        let mut new_node_levels: Vec<Level> = Vec::with_capacity(new_node_level);
        for lvl in 0..new_node_level {
            let left_neighb_idx: usize = update[lvl];
            let left_neighb_old_span: usize = self.nodes[left_neighb_idx].levels[lvl].span;
            let left_neighb_old_forward: Option<usize> =
                self.nodes[left_neighb_idx].levels[lvl].forward;

            self.nodes[left_neighb_idx].levels[lvl].forward = Some(new_idx);
            self.nodes[left_neighb_idx].levels[lvl].span = rank[0] - rank[lvl] + 1;

            new_node_levels.push(Level::new(
                left_neighb_old_forward,
                left_neighb_old_span - (rank[0] - rank[lvl]),
            ));
        }

        if let Some(idx) = reused_free_idx {
            self.nodes[idx] = Node::new(score, member, new_node_levels);
        } else {
            self.nodes.push(Node::new(score, member, new_node_levels));
        }

        // Levels above `new_node_level` skip over the new node, so their span increases by 1.
        for (lvl, &left_idx) in update
            .iter()
            .enumerate()
            .take(self.level)
            .skip(new_node_level)
        {
            self.nodes[left_idx].levels[lvl].span += 1;
        }

        self.len += 1;
    }

    /// Returns the 0-based rank of `(score, member)` in `O(log N)` expected time,
    /// or `None` if not found.
    pub fn rank(&self, score: f64, member: &[u8]) -> Option<usize> {
        let mut steps: usize = 0;
        let mut curr_idx: usize = HEAD_IDX;

        // Step 1: Walk top-down to the rightmost node on level 0 that is smaller than `(score, member)`,
        // adding the span of every hop taken into `steps`.
        for search_lvl in (0..self.level).rev() {
            while let Some(next_idx) = self.nodes[curr_idx].levels[search_lvl].forward {
                let next_node: &Node = &self.nodes[next_idx];
                if Node::cmp_entry(next_node.score, &next_node.member, score, member)
                    == Ordering::Less
                {
                    steps += self.nodes[curr_idx].levels[search_lvl].span;
                    curr_idx = next_idx;
                } else {
                    break;
                }
            }
        }

        // Step 2: `curr_idx` is at 1-based position `steps`, so if the next node on level 0
        // matches `(score, member)`, its 1-based position is `steps + 1` (0-based rank `steps`).
        if let Some(target_idx) = self.nodes[curr_idx].levels[0].forward
            && Node::cmp_entry(
                self.nodes[target_idx].score,
                &self.nodes[target_idx].member,
                score,
                member,
            ) == Ordering::Equal
        {
            Some(steps)
        } else {
            None
        }
    }

    /// Returns member slices for the 0-based inclusive rank range `start..=stop`
    /// in `O(log N + M)` expected time (`M` = number of returned elements).
    pub fn range_by_rank(&self, start: usize, stop: usize) -> Vec<&[u8]> {
        // Step 1: Check bounds and clamp `stop` to the last element.
        if start > stop || start >= self.len {
            return vec![];
        }
        let stop = std::cmp::min(stop, self.len - 1);

        let mut curr_idx: usize = HEAD_IDX;
        let mut traversed: usize = 0;

        // Step 2: Jump in `O(log N)` to 1-based position `start + 1` (0-based rank `start`).
        for search_lvl in (0..self.level).rev() {
            while let Some(next_idx) = self.nodes[curr_idx].levels[search_lvl].forward
                && (traversed + self.nodes[curr_idx].levels[search_lvl].span) <= (start + 1)
            {
                traversed += self.nodes[curr_idx].levels[search_lvl].span;
                curr_idx = next_idx;
            }
        }

        // Step 3: Collect `stop - start + 1` consecutive entries along level `0`.
        std::iter::successors(Some(curr_idx), |&idx| self.nodes[idx].levels[0].forward)
            .take(stop - start + 1)
            .map(|idx| self.nodes[idx].member.as_slice())
            .collect()
    }

    /// Removes `(score, member)` in `O(log N)` expected time and recycles its arena slot.
    /// Returns `true` if removed, or `false` if not found.
    pub fn remove(&mut self, score: f64, member: &[u8]) -> bool {
        let mut update: [usize; MAX_LEVEL] = [HEAD_IDX; MAX_LEVEL];
        let mut curr_idx: usize = HEAD_IDX;

        // Step 1: Search top-down to find `update[lvl]`, the rightmost node smaller than `(score, member)` on each level.
        for search_lvl in (0..self.level).rev() {
            while let Some(target_idx) = self.nodes[curr_idx].levels[search_lvl].forward
                && Node::cmp_entry(
                    self.nodes[target_idx].score,
                    &self.nodes[target_idx].member,
                    score,
                    member,
                ) == Ordering::Less
            {
                curr_idx = target_idx;
            }
            update[search_lvl] = curr_idx;
        }

        // Step 2: Check that the next node on level 0 matches `(score, member)`.
        let Some(target_idx) = self.nodes[curr_idx].levels[0].forward else {
            return false;
        };
        if Node::cmp_entry(
            self.nodes[target_idx].score,
            &self.nodes[target_idx].member,
            score,
            member,
        ) != Ordering::Equal
        {
            return false;
        }

        // Step 3: Bypass `target_idx` and update spans across all active levels.
        // When `target_idx` is the last node on a level, its span is `0`, so writing
        // `left.span += target.span - 1` would underflow `usize` (`0 - 1`).
        // Adding `target.span` first (where `left.span` is already `>= 1`) and subtracting `1`
        // afterward avoids underflow and also handles taller levels that only need `-= 1`.
        for (unsplice_lvl, &left_idx) in update[..self.level].iter().enumerate() {
            if self.nodes[left_idx].levels[unsplice_lvl].forward == Some(target_idx) {
                let remove_node_at_level = self.nodes[target_idx].levels[unsplice_lvl];
                let node_before_remove_node_at_lvl = &mut self.nodes[left_idx].levels[unsplice_lvl];
                node_before_remove_node_at_lvl.forward = remove_node_at_level.forward;
                node_before_remove_node_at_lvl.span += remove_node_at_level.span;
            }
            self.nodes[left_idx].levels[unsplice_lvl].span -= 1;
        }

        // Step 4: Trim any top levels that are now empty, clear the removed node's buffers, and push its index to `free_list`.
        while self.level > 1
            && self.nodes[HEAD_IDX].levels[self.level - 1]
                .forward
                .is_none()
        {
            self.nodes[HEAD_IDX].levels[self.level - 1].span = 0;
            self.level -= 1;
        }

        self.nodes[target_idx].member.clear();
        self.nodes[target_idx].levels.clear();
        self.free_list.push(target_idx);
        self.len -= 1;

        true
    }

    /// Advances the PRNG state using Marsaglia's XorShift64 `(13, 7, 17)` shift triple.
    fn next_rand(&mut self) -> u64 {
        let mut x: u64 = self.rng_state;

        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;

        self.rng_state = x;
        x
    }

    /// Picks a random level count in `1..=MAX_LEVEL`, promoting each level with 25% probability.
    fn random_level(&mut self) -> usize {
        let mut lvl: usize = 1; // Every node has at least 1 level (`levels[0]`).

        while lvl < MAX_LEVEL
            && (self.next_rand() & LEVEL_PROMOTION_MASK) < LEVEL_PROMOTION_THRESHOLD
        {
            lvl += 1;
        }

        lvl
    }
}

impl Default for SkipList {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: verifies that on every active level `0..skiplist.level`,
    /// walking `forward` from `HEAD_IDX` to `None` sums `span`s to `skiplist.len`,
    /// and that unused levels `skiplist.level..MAX_LEVEL` on `HEAD` stay `(None, 0)`.
    fn assert_skiplist_invariants(skiplist: &SkipList) {
        for lvl in 0..skiplist.level {
            let mut idx = HEAD_IDX;
            let mut total_span = 0;
            let mut hops = 0;

            loop {
                total_span += skiplist.nodes[idx].levels[lvl].span;
                match skiplist.nodes[idx].levels[lvl].forward {
                    Some(next_idx) => {
                        if idx != HEAD_IDX {
                            let prev = &skiplist.nodes[idx];
                            let next = &skiplist.nodes[next_idx];
                            assert_eq!(
                                Node::cmp_entry(prev.score, &prev.member, next.score, &next.member),
                                Ordering::Less,
                                "level {lvl} out of order between node {idx} and {next_idx}"
                            );
                        }
                        idx = next_idx;
                        hops += 1;
                        assert!(hops <= skiplist.len, "cycle detected on level {lvl}");
                    }
                    None => break,
                }
            }

            assert_eq!(
                total_span, skiplist.len,
                "span sum mismatch on level {lvl}: expected {}, got {total_span}",
                skiplist.len
            );
        }

        for lvl in skiplist.level..MAX_LEVEL {
            assert!(skiplist.nodes[HEAD_IDX].levels[lvl].forward.is_none());
            assert_eq!(skiplist.nodes[HEAD_IDX].levels[lvl].span, 0);
        }
    }

    #[test]
    fn test_pseudorandomness() {
        let mut skiplist = SkipList::default();
        let mut total_levels = 0;

        for _ in 1..=10000 {
            let random_lvl: usize = skiplist.random_level();
            total_levels += random_lvl;

            assert!((1..=MAX_LEVEL).contains(&random_lvl));
        }

        // We never deviate much from the expected average height of 1/(1 - 0.25) = 1.333
        assert!((1.2..=1.46).contains(&(total_levels as f64 / 10_000.0)));
    }

    #[test]
    fn test_empty_skiplist() {
        let skiplist = SkipList::new();
        assert!(skiplist.is_empty());
        assert_eq!(skiplist.len(), 0);
        assert!(skiplist.entries().is_empty());
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_with_zero_seed_does_not_degenerate() {
        let mut skiplist = SkipList::with_seed(0);
        for i in 0..50 {
            skiplist.insert(i as f64, format!("m{i}").into_bytes());
        }
        assert!(skiplist.level < MAX_LEVEL);
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_insert_out_of_order_sorts_ascending() {
        let mut skiplist = SkipList::new();
        skiplist.insert(30.0, b"carol".to_vec());
        skiplist.insert(10.0, b"alice".to_vec());
        skiplist.insert(25.0, b"carl".to_vec());
        skiplist.insert(20.0, b"bob".to_vec());

        assert_eq!(skiplist.len(), 4);
        assert!(!skiplist.is_empty());
        assert_eq!(
            skiplist.entries(),
            vec![
                (10.0, b"alice".as_slice()),
                (20.0, b"bob".as_slice()),
                (25.0, b"carl".as_slice()),
                (30.0, b"carol".as_slice()),
            ]
        );
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_insert_equal_scores_tie_break_lexicographically() {
        let mut skiplist = SkipList::new();
        skiplist.insert(10.0, b"charlie".to_vec());
        skiplist.insert(10.0, b"alice".to_vec());
        skiplist.insert(10.0, b"bob".to_vec());
        skiplist.insert(10.0, b"al".to_vec());

        assert_eq!(
            skiplist.entries(),
            vec![
                (10.0, b"al".as_slice()),
                (10.0, b"alice".as_slice()),
                (10.0, b"bob".as_slice()),
                (10.0, b"charlie".as_slice()),
            ]
        );
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_insert_negative_zero_normalized_and_tied_with_zero() {
        let mut skiplist = SkipList::new();
        skiplist.insert(0.0, b"b".to_vec());
        skiplist.insert(-0.0, b"a".to_vec());
        skiplist.insert(-0.0, b"c".to_vec());

        let entries = skiplist.entries();
        assert_eq!(
            entries,
            vec![
                (0.0, b"a".as_slice()),
                (0.0, b"b".as_slice()),
                (0.0, b"c".as_slice()),
            ]
        );
        // Verify stored score bits are +0.0 (sign bit positive), not -0.0
        for (score, _) in entries {
            assert!(score.is_sign_positive());
        }
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_insert_extreme_floats() {
        let mut skiplist = SkipList::new();
        skiplist.insert(f64::INFINITY, b"max".to_vec());
        skiplist.insert(0.0, b"zero".to_vec());
        skiplist.insert(f64::NEG_INFINITY, b"min".to_vec());
        skiplist.insert(-42.5, b"neg".to_vec());

        assert_eq!(
            skiplist.entries(),
            vec![
                (f64::NEG_INFINITY, b"min".as_slice()),
                (-42.5, b"neg".as_slice()),
                (0.0, b"zero".as_slice()),
                (f64::INFINITY, b"max".as_slice()),
            ]
        );
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_span_and_order_invariants_across_many_insertions() {
        let mut skiplist = SkipList::with_seed(0xCAFE_BABE_1234_5678);

        // Insert 200 items in pseudo-scrambled order with periodic score ties
        for i in 0..200 {
            let score = ((i * 37) % 50) as f64 - 25.0;
            let member = format!("member-{i:03}").into_bytes();
            skiplist.insert(score, member);
            assert_skiplist_invariants(&skiplist);
        }

        assert_eq!(skiplist.len(), 200);
        let entries = skiplist.entries();
        assert_eq!(entries.len(), 200);
        for window in entries.windows(2) {
            let (s1, m1) = window[0];
            let (s2, m2) = window[1];
            assert_eq!(Node::cmp_entry(s1, m1, s2, m2), Ordering::Less);
        }
    }

    #[test]
    fn test_rank_empty_and_missing_entries() {
        let mut skiplist = SkipList::new();
        assert_eq!(skiplist.rank(10.0, b"alice"), None);

        skiplist.insert(10.0, b"alice".to_vec());
        skiplist.insert(20.0, b"bob".to_vec());

        // Score matches, member differs
        assert_eq!(skiplist.rank(10.0, b"nobody"), None);
        // Member matches, score differs
        assert_eq!(skiplist.rank(99.0, b"alice"), None);
        // Smaller than head / larger than tail
        assert_eq!(skiplist.rank(-5.0, b"first"), None);
        assert_eq!(skiplist.rank(50.0, b"last"), None);
    }

    #[test]
    fn test_rank_basic_ties_and_negative_zero() {
        let mut skiplist = SkipList::new();
        skiplist.insert(20.0, b"carol".to_vec());
        skiplist.insert(0.0, b"bob".to_vec());
        skiplist.insert(-0.0, b"alice".to_vec());
        skiplist.insert(20.0, b"carl".to_vec());

        assert_eq!(skiplist.rank(0.0, b"alice"), Some(0));
        assert_eq!(skiplist.rank(-0.0, b"alice"), Some(0));
        assert_eq!(skiplist.rank(0.0, b"bob"), Some(1));
        assert_eq!(skiplist.rank(20.0, b"carl"), Some(2));
        assert_eq!(skiplist.rank(20.0, b"carol"), Some(3));
    }

    #[test]
    fn test_rank_matches_sorted_index_across_200_entries() {
        let mut skiplist = SkipList::with_seed(0xDEAD_BEEF_4242_1337);
        for i in 0..200 {
            let score = ((i * 53) % 40) as f64 - 20.0;
            let member = format!("player-{i:03}").into_bytes();
            skiplist.insert(score, member);
        }

        for (expected_rank, (score, member)) in skiplist.entries().into_iter().enumerate() {
            assert_eq!(
                skiplist.rank(score, member),
                Some(expected_rank),
                "wrong rank for entry at index {expected_rank}"
            );
        }
    }

    #[test]
    fn test_range_by_rank_bounds_and_slices() {
        let mut skiplist = SkipList::new();
        assert!(skiplist.range_by_rank(0, 5).is_empty());

        for (score, name) in [
            (30.0, b"carol".as_slice()),
            (10.0, b"alice".as_slice()),
            (40.0, b"dave".as_slice()),
            (20.0, b"bob".as_slice()),
        ] {
            skiplist.insert(score, name.to_vec());
        }

        // Full range & clamped stop past len
        assert_eq!(
            skiplist.range_by_rank(0, 3),
            vec![b"alice".as_slice(), b"bob", b"carol", b"dave"]
        );
        assert_eq!(
            skiplist.range_by_rank(0, 999),
            vec![b"alice".as_slice(), b"bob", b"carol", b"dave"]
        );

        // Interior slice & single-element slices
        assert_eq!(
            skiplist.range_by_rank(1, 2),
            vec![b"bob".as_slice(), b"carol"]
        );
        assert_eq!(skiplist.range_by_rank(0, 0), vec![b"alice".as_slice()]);
        assert_eq!(skiplist.range_by_rank(3, 3), vec![b"dave".as_slice()]);

        // Empty / inverted / out-of-bounds ranges
        assert!(skiplist.range_by_rank(2, 1).is_empty());
        assert!(skiplist.range_by_rank(4, 10).is_empty());
    }

    #[test]
    fn test_range_by_rank_across_200_entries() {
        let mut skiplist = SkipList::with_seed(0xABCD_EF01_2345_6789);
        for i in 0..200usize {
            let score = ((i * 29) % 35) as f64;
            skiplist.insert(score, format!("item-{i:03}").into_bytes());
        }

        let all_members: Vec<&[u8]> = skiplist.entries().into_iter().map(|(_, m)| m).collect();

        for (start, stop) in [(0, 0), (0, 199), (15, 42), (99, 99), (150, 250)] {
            let clamped_stop = std::cmp::min(stop, all_members.len() - 1);
            assert_eq!(
                skiplist.range_by_rank(start, stop),
                all_members[start..=clamped_stop]
            );
        }
    }

    #[test]
    fn test_remove_empty_and_missing_returns_false() {
        let mut skiplist = SkipList::new();
        assert!(!skiplist.remove(10.0, b"alice"));

        skiplist.insert(10.0, b"alice".to_vec());
        skiplist.insert(20.0, b"bob".to_vec());

        assert!(!skiplist.remove(10.0, b"bob"));
        assert!(!skiplist.remove(99.0, b"alice"));
        assert_eq!(skiplist.len(), 2);
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_remove_head_middle_tail_and_to_empty() {
        let mut skiplist = SkipList::new();
        skiplist.insert(10.0, b"alice".to_vec());
        skiplist.insert(20.0, b"bob".to_vec());
        skiplist.insert(30.0, b"carol".to_vec());
        skiplist.insert(40.0, b"dave".to_vec());

        // Remove middle ("bob")
        assert!(skiplist.remove(20.0, b"bob"));
        assert_eq!(skiplist.len(), 3);
        assert_eq!(skiplist.rank(20.0, b"bob"), None);
        assert_eq!(skiplist.rank(30.0, b"carol"), Some(1));
        assert_skiplist_invariants(&skiplist);

        // Remove head ("alice")
        assert!(skiplist.remove(10.0, b"alice"));
        assert_eq!(skiplist.len(), 2);
        assert_eq!(skiplist.rank(30.0, b"carol"), Some(0));
        assert_skiplist_invariants(&skiplist);

        // Remove tail ("dave")
        assert!(skiplist.remove(40.0, b"dave"));
        assert_eq!(skiplist.len(), 1);
        assert_skiplist_invariants(&skiplist);

        // Remove last remaining ("carol") -> back to empty & level 1
        assert!(skiplist.remove(30.0, b"carol"));
        assert!(skiplist.is_empty());
        assert_eq!(skiplist.level, 1);
        assert!(skiplist.entries().is_empty());
        assert_skiplist_invariants(&skiplist);
    }

    #[test]
    fn test_remove_recycles_free_list_and_preserves_invariants_at_scale() {
        let mut skiplist = SkipList::with_seed(0x1357_9BDF_2468_ACE0);
        for i in 0..150usize {
            skiplist.insert((i % 30) as f64, format!("k-{i:03}").into_bytes());
        }
        let peak_arena_len = skiplist.nodes.len();
        assert_eq!(peak_arena_len, 151); // sentinel + 150 nodes

        // Remove half the elements in scrambled order, checking invariants every step
        for i in (0..150usize).step_by(2) {
            assert!(skiplist.remove((i % 30) as f64, format!("k-{i:03}").as_bytes()));
            assert_skiplist_invariants(&skiplist);
        }
        assert_eq!(skiplist.len(), 75);
        assert_eq!(skiplist.free_list.len(), 75);

        // Re-insert 75 new elements (simulating ZADD score updates!) — arena should NOT grow!
        for i in 0..75usize {
            skiplist.insert(100.0 + i as f64, format!("updated-{i:03}").into_bytes());
            assert_skiplist_invariants(&skiplist);
        }
        assert_eq!(skiplist.len(), 150);
        assert_eq!(skiplist.free_list.len(), 0);
        assert_eq!(skiplist.nodes.len(), peak_arena_len);
    }
}
