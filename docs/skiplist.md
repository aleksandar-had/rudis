# Skip lists

A sorted linked list makes insertion and deletion cheap once you reach the right spot, because you only rewire neighbor links without shifting elements in memory. Finding that spot is the slow part: starting at the head and checking nodes one by one takes `O(N)` steps.

A skip list keeps that sorted linked list on its bottom layer (`Level 0`) and stacks sparser layers of forward links above it so searches can jump across many nodes at once.

## Structure and top-down search

Every item in a skip list is a single node that holds a value and an array of `1` to `MAX_LEVEL` forward links:

- `Level 0` connects every node in sorted order, starting from a dummy `HEAD` node at the left.
- `Level 1` connects a subset of those same nodes, skipping several `Level 0` items per hop.
- Higher levels connect progressively fewer nodes and cover wider gaps.

![Skip list structure and top-down search](assets/skiplist-structure.jpg)

Searching for a value (say `35` in the diagram above) starts at `HEAD` on the highest active level and repeats two rules:

1. Look at the next node on the current level. While its value is smaller than the target, move right.
2. As soon as the next node is greater than or equal to the target (or hits `END`), drop down one level on the same node and continue from there.

Dropping down a level keeps your horizontal progress. In the diagram, `Level 2` jumps from `HEAD` to `20`, sees that `50` would overshoot `35`, and drops to `Level 1` on node `20`. `Level 1` advances to `30`, sees `50` again, and drops to `Level 0`, where the next node is `40`. At that point the search stops: `30` is the rightmost node smaller than `35`, so if `35` were in the list it would sit right after `30` on `Level 0`.

## Why node heights are chosen at random

If you tried to space upper-level links with a fixed rule, such as giving every 4th node a `Level 1` link and every 16th node a `Level 2` link, search would look just like binary search on a static list. That fixed pattern breaks as soon as you insert or remove an item near the front: inserting `5` before `10` shifts node `#4` to `#5` and node `#8` to `#9`, so keeping every 4th node tall would mean rebuilding heights across the rest of the list in `O(N)` time.

![Random heights vs fixed spacing](assets/skiplist-random-levels.jpg)

William Pugh's skip list avoids global updates by picking each node's height randomly once when it is inserted and never changing that height afterward:

1. Start the new node with `1` level (`Level 0`).
2. Flip a weighted coin with promotion probability `p = 1/4`. On heads, add one more level and flip again, stopping on the first tails (or at a fixed cap such as `32`).

Because every node runs the same independent coin flips, roughly `1/4` of any slice of nodes reach `Level 1`, `1/16` reach `Level 2`, and `1/64` reach `Level 3`, regardless of insertion order. Each step down a level narrows the remaining gap to about four nodes on average, giving `O(log N)` expected search time without tree rotations or rebalancing. At `p = 1/4`, `1,000,000` items need about `10` levels (`log4(1,000,000)`), and the average node stores only `1 / (1 - 0.25) = 1.33` forward links.

## Tracking positions with `span`

Plain forward links let you find a value by key in `O(log N)` time, but they hide how many items you skipped along the way. Jumping from `HEAD` straight to `20` on `Level 2` does not tell you whether `20` is the 2nd item or the 2,000th.

To support fast positional queries (finding an item's 0-based rank, or fetching items `#start` through `#stop`), every forward link also stores a `span`: the number of `Level 0` steps that link covers.

![Link spans and positional queries](assets/skiplist-spans-and-rank.jpg)

Treat `HEAD` as position `0` and the stored items as 1-based positions `1..=length`:

- A link from node `u` to node `v` has `span = pos(v) - pos(u)` (for example, `1` on `Level 0`, or `2` when jumping from `HEAD` at `pos 0` to `20` at `pos 2`).
- A link that points to `END` stores `length - pos(u)`, the count of items remaining after `u` (`0` when `u` is the last item in the list).

Storing remaining counts on `END` links means the spans along every active level always sum to the list length. With spans in place, two positional operations fall straight out of top-down search:

- Finding an item's rank: run the standard top-down search while adding the `span` of every link you follow. If `HEAD` starts at `0` and you reach the node right before your target after `k` total steps, the target sits at 1-based position `k + 1` (0-based rank `k`).
- Fetching a slice `[start..stop]`: jump forward on each level whenever `steps_so_far + link.span <= start + 1`. That lands directly on position `start + 1` (0-based rank `start`) in `O(log N)` hops, and from there you walk `Level 0` to read the next `stop - start + 1` items in order.

## Inserting a node step by step

Inserting a new item (such as `25` into `[10, 20, 30]`) has to wire the new node into its levels and keep every `span` accurate. Doing that takes three passes over at most `MAX_LEVEL` links.

![Inserting a node step by step](assets/skiplist-insert-steps.jpg)

### Step 1: Search top-down and remember each level's left neighbor

Walk from the top level down to `Level 0` searching for `25`, adding spans as you move right. On each level where you drop down, record two numbers:

- Which node you stopped at (`left[level]`), because `25` will go somewhere to its right.
- That node's 1-based position from `HEAD` (`left_pos[level]`).

In the diagram, `Level 2` and `Level 1` both stop at `10` (`pos 1`), while `Level 0` advances one more step and stops at `20` (`pos 2`). Stopping at `pos 2` on `Level 0` fixes the new node's 1-based position at `new_pos = 2 + 1 = 3`.

### Step 2: Pick a height and split spans on the new node's levels

Next, flip the `1/4` coin to pick the new node's height (say `2`, meaning `Level 0` and `Level 1`). If the new node is taller than the list's current height, `HEAD` initializes each newly reached top level with `left = HEAD`, `left_pos = 0`, and `old_span = length` (since `HEAD` previously spanned the whole list to `END` on that level).

On each level from `0` up to the new node's height, `left[level]` used to jump across `old_span` steps to its old target. Placing the new node inside that gap increases the total distance across the gap to `old_span + 1`, split at `new_pos`:

- From `left[level]` to the new node: `new_pos - left_pos[level]` steps.
- From the new node to the old target: `(old_span + 1) - (new_pos - left_pos[level])` steps.

In Step 2 of the diagram, `10` (`pos 1`) used to link to `30` on `Level 1` with `old_span = 2`. With `25` inserted at `pos 3`, the total gap becomes `3`: `10 -> 25` gets `3 - 1 = 2`, and `25 -> 30` gets the remaining `3 - 2 = 1`.

### Step 3: Increment spans on taller levels

Any active level above the new node's height (`Level 2` in Step 3) does not link to the new node at all. Its recorded `left[level]` link jumps clean over `new_pos`, so one extra item now sits underneath that link and its `span` increases by `1` (`2 -> 3`).

## Removing a node

Removing an item reverses insertion using the same top-down search:

1. Walk top-down to record `left[level]` (the rightmost node smaller than the target) on every active level. If the next node on `Level 0` does not match the target, stop and report not found.
2. On levels where `left[level]` points directly to the removed node, point `left[level]` to the removed node's next node and combine their spans minus `1`: `(left.span + removed.span) - 1`.
3. On taller levels where `left[level]` already jumped past the removed node, one item disappeared underneath that link, so subtract `1` from `left.span`.
4. If the highest levels on `HEAD` now point straight to `END`, lower the list's active level count until the top level is non-empty (keeping at least `1` level).

![Removing a node and contracting spans](assets/skiplist-remove.jpg)

## How this maps to Rudis (`src/store/skiplist.rs`)

Rudis uses `SkipList` inside Sorted Sets (`ZADD`, `ZRANGE`, `ZRANK`, `ZSCORE`, `ZCARD`), paired with a `HashMap<Vec<u8>, f64>` that maps each member to its current score in `O(1)`. Rust's standard `BTreeSet` keeps items sorted in `O(log N)` time, but does not expose subtree counts on internal nodes, which would force `ZRANK` and offset `ZRANGE` queries to scan from the beginning in `O(N)`.

![Logical sorted view vs flat Vec arena](assets/skiplist-arena.jpg)

Multiple forward links point to the same skip-list node at once, which makes ownership awkward with pointers in safe Rust. `SkipList` stores all nodes in a `Vec<Node>` (`nodes[0]` is `HEAD`) and represents forward links as `Option<usize>` indices into that vector. Nodes stay in `Vec` in insertion order; when `remove` deletes a node, it clears that slot's buffers and pushes the index onto `free_list` so a later `insert` can reuse it in `O(1)`. Using indices keeps the whole structure safe, `Clone`, and `Send + Sync` without per-node locks.

Entries sort by `f64` score ascending and break ties by raw member bytes (`[u8]`). Rust's `f64::total_cmp` follows IEEE-754 `totalOrder`, which places `-0.0` before `+0.0`, while Redis treats `-0.0` and `0.0` as identical scores (`NaN` is rejected during command parsing). Both `Node::cmp_entry` and `insert` map `-0.0` to `0.0` first.

Level heights use `MAX_LEVEL = 32` and `P = 0.25` via a small built-in 64-bit XorShift generator, avoiding an external RNG crate and letting unit tests pass a fixed seed to `SkipList::with_seed`. Finally, because `span` is unsigned (`usize`), a removed node at the end of a level has `span == 0`, so `removed.span - 1` would underflow. In `remove`, `left.span` (always `>= 1` when it points to the removed node) adds `removed.span` first and subtracts `1` afterward across all active levels.
