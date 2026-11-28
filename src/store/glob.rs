use std::cmp::{max, min};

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
    glob_match_recursive(&pattern, &text, 0, 0)
}

fn glob_match_recursive(pattern: &[char], text: &[char], pi: usize, ti: usize) -> bool {
    // Base case: pattern exhausted
    if pi == pattern.len() {
        return ti == text.len();
    }

    match pattern[pi] {
        '*' => {
            // Try matching * with 0 or more characters
            for i in ti..=text.len() {
                if glob_match_recursive(pattern, text, pi + 1, i) {
                    return true;
                }
            }
            false
        }
        '?' => {
            // Match exactly one character
            if ti < text.len() {
                glob_match_recursive(pattern, text, pi + 1, ti + 1)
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
                glob_match_recursive(pattern, text, next_pi, ti + 1)
            } else {
                false
            }
        }
        '[' => {
            if ti < text.len() {
                if let Some((true, next_pi)) = match_char_from_group(pattern, pi, text[ti]) {
                    glob_match_recursive(pattern, text, next_pi, ti + 1)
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
                glob_match_recursive(pattern, text, pi + 1, ti + 1)
            } else {
                false
            }
        }
    }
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
}
