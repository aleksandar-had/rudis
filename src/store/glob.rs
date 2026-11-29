use std::{
    cmp::{max, min},
    collections::HashSet,
};

// Matches Redis's 1000 nesting limit and stays well within 2 MiB debug/Tokio thread stacks.
// TODO: Rework `glob_match_recursive` to step over non-`*` tokens iteratively in a loop
// (like Redis's `stringmatchlen`) so only `*` branches consume stack frames.
const MAX_RECURSION_DEPTH: usize = 1000;

/// Match `text` against a Redis-style glob `pattern`.
///
/// Supported syntax:
/// - `*` — any sequence of characters (including empty)
/// - `?` — any single character
/// - `[abc]` / `[a-z]` — any single character in the set or range (reversed ranges like `[z-a]` swap endpoints, matching Redis)
/// - `[^abc]` / `[^a-z]` — any single character not in the set or range
/// - `\x` — literal character `x` (escapes wildcards, brackets, and `\`; a trailing `\` matches literal `\`)
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut failed_match: HashSet<(usize, usize)> = HashSet::new();
    glob_match_recursive(&pattern, &text, 0, 0, 0, &mut failed_match)
}

fn glob_match_recursive(
    pattern: &[char],
    text: &[char],
    pi: usize,
    ti: usize,
    depth: usize,
    failed_match: &mut HashSet<(usize, usize)>,
) -> bool {
    // Safety guard for extremely deep recursion stacks
    if depth > MAX_RECURSION_DEPTH {
        return false;
    }

    // Base case: pattern exhausted
    if pi == pattern.len() {
        return ti == text.len();
    }

    // Memoization optimization to prevent computing a known attempt
    if failed_match.contains(&(pi, ti)) {
        return false;
    }

    let match_attempt: bool = match pattern[pi] {
        '*' => {
            // Optimize consecutive '*', so '*****' gets parsed as a single '*'
            let mut next_non_star_idx = pi + 1;
            while next_non_star_idx < pattern.len() && pattern[next_non_star_idx] == '*' {
                next_non_star_idx += 1;
            }

            // Try matching * with 0 or more characters
            for i in ti..=text.len() {
                if glob_match_recursive(
                    pattern,
                    text,
                    next_non_star_idx,
                    i,
                    depth + 1,
                    failed_match,
                ) {
                    return true;
                }
            }
            false
        }
        '?' => {
            // Match exactly one character
            if ti < text.len() {
                glob_match_recursive(pattern, text, pi + 1, ti + 1, depth + 1, failed_match)
            } else {
                false
            }
        }
        '\\' => {
            // Match an escaped character
            let (expected, next_pi) = match pattern.get(pi + 1) {
                Some(&escaped) => (escaped, pi + 2),
                None => ('\\', pi + 1),
            };
            if ti < text.len() && text[ti] == expected {
                glob_match_recursive(pattern, text, next_pi, ti + 1, depth + 1, failed_match)
            } else {
                false
            }
        }
        '[' => {
            if ti < text.len() {
                if let Some((true, next_pi)) = match_char_from_group(pattern, pi, text[ti]) {
                    glob_match_recursive(pattern, text, next_pi, ti + 1, depth + 1, failed_match)
                } else {
                    false
                }
            } else {
                false
            }
        }
        c => {
            // Match literal character
            if ti < text.len() && text[ti] == c {
                glob_match_recursive(pattern, text, pi + 1, ti + 1, depth + 1, failed_match)
            } else {
                false
            }
        }
    };

    // Only store failed matches to prevent unnecessary future attempts
    if !match_attempt {
        failed_match.insert((pi, ti));
    }

    match_attempt
}

/// Parse a `[...]` character group starting at `pattern[pi]` (`'['`) and test `target` against it.
/// Returns `Some((matched, next_pi))` where `next_pi` points one past the closing `']'`,
/// or `None` if the bracket group is unclosed/malformed.
fn match_char_from_group(pattern: &[char], pi: usize, target: char) -> Option<(bool, usize)> {
    let mut idx: usize = pi + 1;
    let mut negated: bool = false;
    let mut matched: bool = false;

    if idx < pattern.len() && pattern[idx] == '^' {
        negated = true;
        idx += 1;
    }

    while idx < pattern.len() {
        // An unescaped closing bracket marks a complete group
        // If the function doesn't enter this block at some point, then the group syntax is malformed
        if pattern[idx] == ']' {
            let matched = if negated { !matched } else { matched };
            return Some((matched, idx + 1));
        }

        if pattern[idx] == '\\' {
            // Parse escaped chars directly
            if idx + 1 < pattern.len() {
                matched = matched || pattern[idx + 1] == target;
                idx += 2;
            } else {
                // A malformed group such as "[ab\"
                return None;
            }
        } else if idx + 2 < pattern.len() && pattern[idx + 1] == '-' && pattern[idx + 2] != ']' {
            // Anticipate ranges and treat them specially, e.g. a-z, A-Z, 0-9, 0-a
            // Follow Redis' behavior of swapping start..end if start > end, so "z-a" becomes "a-z"
            // I know I can use Ord built-in comparison a.min(b), IMO it reads poorly, hence the min(a, b)
            let start = min(pattern[idx], pattern[idx + 2]);
            let end = max(pattern[idx], pattern[idx + 2]);

            matched = matched || (start..=end).contains(&target);
            idx += 3;
        } else {
            matched = matched || pattern[idx] == target;
            idx += 1;
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glob_match_star() {
        assert!(glob_match("*", "anything"));
        assert!(glob_match("*", ""));
        assert!(glob_match("foo*", "foobar"));
        assert!(glob_match("foo*", "foo"));
        assert!(glob_match("*bar", "foobar"));
        assert!(glob_match("*bar", "bar"));
        assert!(glob_match("*oba*", "foobar"));
        assert!(!glob_match("foo*", "bar"));
        assert!(!glob_match("*foo", "foobar"));
    }

    #[test]
    fn test_glob_match_question() {
        assert!(glob_match("?", "a"));
        assert!(!glob_match("?", ""));
        assert!(!glob_match("?", "ab"));
        assert!(glob_match("fo?", "foo"));
        assert!(glob_match("f??", "foo"));
        assert!(!glob_match("f?", "foo"));
        assert!(glob_match("???", "abc"));
    }

    #[test]
    fn test_glob_match_backslash() {
        assert!(glob_match(r"a\\b", r"a\b"));
        assert!(glob_match(r"a\b", "ab"));
        assert!(glob_match(r"a\", r"a\"));
        assert!(glob_match(r"a\*b", "a*b"));
        assert!(glob_match(r"a\?b", "a?b"));

        assert!(!glob_match(r"a\", "a"));
        assert!(!glob_match(r"a\", r"a\xyz"));
        assert!(!glob_match(r"a\", "ax"));
        assert!(!glob_match(r"a\*b", "axb"));
        assert!(!glob_match(r"a\*b", "a*xxxxb"));
    }

    #[test]
    fn test_glob_match_group() {
        assert!(glob_match("[abc]", "a"));
        assert!(glob_match("[abc]", "b"));
        assert!(glob_match("[abc]", "c"));
        assert!(glob_match("h[ae]llo", "hallo"));
        assert!(glob_match("h[ae]llo", "hello"));
        assert!(!glob_match("[abc]", "d"));
        assert!(!glob_match("[abc]", ""));
        assert!(!glob_match("[abc]", "ab"));
        assert!(!glob_match("h[ae]llo", "hillo"));
        assert!(!glob_match("h[ae]llo", "haello"));

        // Negated character sets
        assert!(glob_match("[^abc]", "d"));
        assert!(glob_match("h[^e]llo", "hallo"));
        assert!(!glob_match("[^abc]", "a"));
        assert!(!glob_match("[^abc]", "c"));
        assert!(!glob_match("[^abc]", ""));
        assert!(!glob_match("h[^e]llo", "hello"));

        // '^' only negates when first; '\^' escapes leading '^'
        assert!(glob_match("a[b^c]d", "abd"));
        assert!(glob_match("a[b^c]d", "a^d"));
        assert!(glob_match("a[b^c]d", "acd"));
        assert!(!glob_match("a[b^c]d", "axd"));
        assert!(glob_match(r"[\^a]", "^"));
        assert!(glob_match(r"[\^a]", "a"));
        assert!(!glob_match(r"[\^a]", "b"));

        // Escapes inside and outside brackets
        assert!(glob_match(r"[\]]", "]"));
        assert!(glob_match(r"[\]a]", "]"));
        assert!(glob_match(r"[\]a]", "a"));
        assert!(!glob_match(r"[\]a]", "b"));
        assert!(glob_match(r"[\\]", r"\"));
        assert!(!glob_match(r"[\\]", "a"));
        assert!(glob_match(r"\[abc\]", "[abc]"));
        assert!(!glob_match(r"\[abc\]", "a"));

        // '*' and '?' inside brackets are literal characters, not wildcards
        assert!(glob_match("[*?]", "*"));
        assert!(glob_match("[*?]", "?"));
        assert!(!glob_match("[*?]", "a"));

        // Multiple groups + wildcards
        assert!(glob_match("[ab][cd]*", "ac_rest"));
        assert!(!glob_match("[ab][cd]*", "aa_rest"));

        // Empty and malformed groups
        assert!(!glob_match("[]", "a"));
        assert!(!glob_match("[]", ""));
        assert!(glob_match("[^]", "a"));
        assert!(!glob_match("[", "["));
        assert!(!glob_match("[abc", "a"));
        assert!(!glob_match("[^abc", "d"));
        assert!(!glob_match(r"[ab\", "a"));
    }

    #[test]
    fn test_glob_match_range() {
        // Basic letter and digit ranges
        assert!(glob_match("[a-z]", "a"));
        assert!(glob_match("[a-z]", "m"));
        assert!(glob_match("[a-z]", "z"));
        assert!(!glob_match("[a-z]", "A"));
        assert!(!glob_match("[a-z]", "0"));
        assert!(!glob_match("[a-z]", "-"));
        assert!(!glob_match("[a-z]", ""));

        // Multiple ranges + literal char in one group
        assert!(glob_match("[a-zA-Z0-9_]", "g"));
        assert!(glob_match("[a-zA-Z0-9_]", "Q"));
        assert!(glob_match("[a-zA-Z0-9_]", "7"));
        assert!(glob_match("[a-zA-Z0-9_]", "_"));
        assert!(!glob_match("[a-zA-Z0-9_]", "-"));
        assert!(!glob_match("[a-zA-Z0-9_]", ":"));

        // Negated ranges
        assert!(glob_match("[^0-9]", "a"));
        assert!(glob_match("[^0-9]", "-"));
        assert!(!glob_match("[^0-9]", "0"));
        assert!(!glob_match("[^0-9]", "5"));
        assert!(!glob_match("[^0-9]", "9"));
        assert!(!glob_match("[^0-9]", ""));

        // Leading, trailing, and escaped '-' treated literally
        assert!(glob_match("[-a]", "-"));
        assert!(glob_match("[-a]", "a"));
        assert!(!glob_match("[-a]", "b"));
        assert!(glob_match("[a-]", "-"));
        assert!(glob_match("[a-]", "a"));
        assert!(!glob_match("[a-]", "b"));
        assert!(glob_match(r"[a\-z]", "a"));
        assert!(glob_match(r"[a\-z]", "-"));
        assert!(glob_match(r"[a\-z]", "z"));
        assert!(!glob_match(r"[a\-z]", "m"));

        // Reversed ranges (Redis swaps start and end when start > end)
        assert!(glob_match("[z-a]", "a"));
        assert!(glob_match("[z-a]", "m"));
        assert!(glob_match("[z-a]", "z"));
        assert!(!glob_match("[z-a]", "0"));
        assert!(glob_match("[a-0]", "0"));
        assert!(glob_match("[a-0]", "A"));
        assert!(glob_match("[a-0]", "a"));
        assert!(!glob_match("[a-0]", "b"));
        assert!(!glob_match("[a-0]", "/"));

        // Realistic Redis key patterns & malformed ranges
        assert!(glob_match("user:[0-9][0-9]:*", "user:42:profile"));
        assert!(!glob_match("user:[0-9][0-9]:*", "user:4a:profile"));
        assert!(!glob_match("[a-z", "m"));
    }

    #[test]
    fn test_glob_match_literal() {
        assert!(glob_match("exact", "exact"));
        assert!(!glob_match("exact", "exactx"));
        assert!(!glob_match("exactx", "exact"));
        assert!(!glob_match("foo", "bar"));
    }

    #[test]
    fn test_glob_match_combined() {
        assert!(glob_match("user:*:name", "user:123:name"));
        assert!(glob_match("user:*:name", "user::name"));
        assert!(!glob_match("user:*:name", "user:123:age"));
        assert!(glob_match("key?_*", "key1_value"));
        assert!(glob_match("key?_*", "key1_"));
        assert!(!glob_match("key?_*", "key12_value"));
        assert!(glob_match("*?*", "a"));
        assert!(!glob_match("*?*", ""));
    }

    #[test]
    fn test_glob_match_backtracking_and_depth_limit() {
        let start = std::time::Instant::now();

        // CVE-2022-36021 style exponential backtracking traps
        let text_50a = "a".repeat(50);
        let text_50a_b = format!("{}b", text_50a);
        assert!(!glob_match("*a*a*a*a*a*a*a*a*a*a*b", &text_50a));
        assert!(glob_match("*a*a*a*a*a*a*a*a*a*a*b", &text_50a_b));

        // Redundant consecutive '*'s + character groups
        let stars_b = format!("{}b", "*".repeat(30));
        assert!(!glob_match(&stars_b, &text_50a));
        assert!(glob_match(&stars_b, &text_50a_b));
        assert!(!glob_match("*[a-z]*[a-z]*[a-z]*[a-z]*[a-z]*9", &text_50a));

        assert!(
            start.elapsed() < std::time::Duration::from_millis(100),
            "glob backtracking took too long: {:?}",
            start.elapsed()
        );

        // Long text with '*' only consumes depth per pattern step, not per text char
        assert!(glob_match(
            "user:*",
            &format!("user:{}", "x".repeat(10_000))
        ));

        // Exact recursion depth boundary (protects against stack overflow)
        let at_limit_pat = "?".repeat(MAX_RECURSION_DEPTH);
        let at_limit_txt = "a".repeat(MAX_RECURSION_DEPTH);
        assert!(glob_match(&at_limit_pat, &at_limit_txt));

        let over_limit_pat = "?".repeat(MAX_RECURSION_DEPTH + 1);
        let over_limit_txt = "a".repeat(MAX_RECURSION_DEPTH + 1);
        assert!(!glob_match(&over_limit_pat, &over_limit_txt));
    }
}
