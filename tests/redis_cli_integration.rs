use std::process::{Command, Stdio};

/// Helper to check if redis-cli is available
fn redis_cli_available() -> bool {
    Command::new("redis-cli")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

/// Helper to run redis-cli command against our server
fn run_redis_cli(args: &[&str]) -> Result<String, String> {
    let output = Command::new("redis-cli")
        .args(["-p", "6379"])
        .args(args)
        .output()
        .map_err(|e| format!("Failed to execute redis-cli: {}", e))?;

    if output.status.success() {
        String::from_utf8(output.stdout)
            .map(|s| s.trim().to_string())
            .map_err(|e| format!("Invalid UTF-8 output: {}", e))
    } else {
        Err(String::from_utf8_lossy(&output.stderr).to_string())
    }
}

/// Check if server is running by trying to ping it
fn server_is_running() -> bool {
    run_redis_cli(&["PING"]).is_ok()
}

fn skip_if_unavailable() -> bool {
    if !redis_cli_available() {
        eprintln!("redis-cli not found, skipping integration test");
        return true;
    }
    if !server_is_running() {
        eprintln!("Server not running. Run with: ./run_integration_tests.sh");
        return true;
    }
    false
}

#[test]
fn test_redis_cli_ping() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["PING"]);
    assert!(result.is_ok(), "PING command failed: {:?}", result);
    assert_eq!(result.unwrap(), "PONG");
}

#[test]
fn test_redis_cli_ping_with_message() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["PING", "hello"]);
    assert!(result.is_ok(), "PING with message failed: {:?}", result);
    assert_eq!(result.unwrap(), "hello");
}

#[test]
fn test_redis_cli_ping_case_insensitive() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["ping"]);
    assert!(result.is_ok(), "ping (lowercase) failed: {:?}", result);
    assert_eq!(result.unwrap(), "PONG");
}

#[test]
fn test_redis_cli_ping_with_spaces() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["PING", "hello world"]);
    assert!(result.is_ok(), "PING with spaces failed: {:?}", result);
    assert_eq!(result.unwrap(), "hello world");
}

#[test]
fn test_redis_cli_unknown_command() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["NOTACOMMAND"]);
    if let Ok(output) = result {
        assert!(
            output.contains("ERR") || output.contains("unknown"),
            "Expected error for unknown command, got: {}",
            output
        );
    }
}

#[test]
fn test_redis_cli_multiple_pings() {
    if skip_if_unavailable() {
        return;
    }

    for i in 0..5 {
        let msg = format!("message{}", i);
        let result = run_redis_cli(&["PING", &msg]);
        assert!(result.is_ok(), "PING #{} failed: {:?}", i, result);
        assert_eq!(result.unwrap(), msg);
    }
}

#[test]
fn test_redis_cli_ping_empty_string() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["PING", ""]);
    assert!(
        result.is_ok(),
        "PING with empty string failed: {:?}",
        result
    );
    assert_eq!(result.unwrap(), "");
}

// Phase 2 integration tests

#[test]
fn test_redis_cli_set_get() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["SET", "testkey", "testvalue"]);
    assert!(result.is_ok(), "SET failed: {:?}", result);
    assert_eq!(result.unwrap(), "OK");

    let result = run_redis_cli(&["GET", "testkey"]);
    assert!(result.is_ok(), "GET failed: {:?}", result);
    assert_eq!(result.unwrap(), "testvalue");
}

#[test]
fn test_redis_cli_get_nonexistent() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["GET", "nonexistent_key_12345"]);
    assert!(result.is_ok(), "GET nonexistent failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.is_empty() || output == "(nil)");
}

#[test]
fn test_redis_cli_del() {
    if skip_if_unavailable() {
        return;
    }

    // Set a key first
    run_redis_cli(&["SET", "delkey", "value"]).unwrap();

    let result = run_redis_cli(&["DEL", "delkey"]);
    assert!(result.is_ok(), "DEL failed: {:?}", result);
    assert_eq!(result.unwrap(), "1");

    // Verify it's gone
    let result = run_redis_cli(&["GET", "delkey"]);
    assert!(result.is_ok());
}

#[test]
fn test_redis_cli_setnx() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up first
    let _ = run_redis_cli(&["DEL", "setnxkey"]);

    // First SETNX should succeed
    let result = run_redis_cli(&["SETNX", "setnxkey", "first"]);
    assert!(result.is_ok(), "SETNX failed: {:?}", result);
    assert_eq!(result.unwrap(), "1");

    // Second SETNX should fail
    let result = run_redis_cli(&["SETNX", "setnxkey", "second"]);
    assert!(result.is_ok(), "SETNX failed: {:?}", result);
    assert_eq!(result.unwrap(), "0");

    // Value should be "first"
    let result = run_redis_cli(&["GET", "setnxkey"]);
    assert_eq!(result.unwrap(), "first");
}

#[test]
fn test_redis_cli_incr_decr() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up and set initial value
    let _ = run_redis_cli(&["DEL", "counter"]);
    run_redis_cli(&["SET", "counter", "10"]).unwrap();

    let result = run_redis_cli(&["INCR", "counter"]);
    assert!(result.is_ok(), "INCR failed: {:?}", result);
    assert_eq!(result.unwrap(), "11");

    let result = run_redis_cli(&["INCRBY", "counter", "5"]);
    assert!(result.is_ok(), "INCRBY failed: {:?}", result);
    assert_eq!(result.unwrap(), "16");

    let result = run_redis_cli(&["DECR", "counter"]);
    assert!(result.is_ok(), "DECR failed: {:?}", result);
    assert_eq!(result.unwrap(), "15");

    let result = run_redis_cli(&["DECRBY", "counter", "3"]);
    assert!(result.is_ok(), "DECRBY failed: {:?}", result);
    assert_eq!(result.unwrap(), "12");
}

#[test]
fn test_redis_cli_incr_new_key() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up
    let _ = run_redis_cli(&["DEL", "newcounter"]);

    let result = run_redis_cli(&["INCR", "newcounter"]);
    assert!(result.is_ok(), "INCR new key failed: {:?}", result);
    assert_eq!(result.unwrap(), "1");
}

#[test]
fn test_redis_cli_mset_mget() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["MSET", "mkey1", "mval1", "mkey2", "mval2", "mkey3", "mval3"]);
    assert!(result.is_ok(), "MSET failed: {:?}", result);
    assert_eq!(result.unwrap(), "OK");

    let result = run_redis_cli(&["MGET", "mkey1", "mkey2", "mkey3"]);
    assert!(result.is_ok(), "MGET failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("mval1"));
    assert!(output.contains("mval2"));
    assert!(output.contains("mval3"));
}

#[test]
fn test_redis_cli_setex() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["SETEX", "exkey", "10", "temporary"]);
    assert!(result.is_ok(), "SETEX failed: {:?}", result);
    assert_eq!(result.unwrap(), "OK");

    let result = run_redis_cli(&["GET", "exkey"]);
    assert!(result.is_ok(), "GET after SETEX failed: {:?}", result);
    assert_eq!(result.unwrap(), "temporary");
}

// Phase 3 integration tests

#[test]
fn test_redis_cli_expire_ttl() {
    if skip_if_unavailable() {
        return;
    }

    // Set a key
    run_redis_cli(&["SET", "ttlkey", "value"]).unwrap();

    // Set expiration
    let result = run_redis_cli(&["EXPIRE", "ttlkey", "100"]);
    assert!(result.is_ok(), "EXPIRE failed: {:?}", result);
    assert_eq!(result.unwrap(), "1");

    // Check TTL
    let result = run_redis_cli(&["TTL", "ttlkey"]);
    assert!(result.is_ok(), "TTL failed: {:?}", result);
    let ttl: i64 = result.unwrap().parse().unwrap();
    assert!((99..=100).contains(&ttl), "TTL was {}", ttl);
}

#[test]
fn test_redis_cli_expire_negative_deletes() {
    if skip_if_unavailable() {
        return;
    }

    // Set a key
    run_redis_cli(&["SET", "negexpkey", "value"]).unwrap();

    // Negative expire should delete the key
    let result = run_redis_cli(&["EXPIRE", "negexpkey", "-1"]);
    assert!(result.is_ok(), "EXPIRE negative failed: {:?}", result);
    assert_eq!(result.unwrap(), "1");

    // Key should be gone
    let result = run_redis_cli(&["GET", "negexpkey"]);
    let output = result.unwrap();
    assert!(output.is_empty() || output == "(nil)");
}

#[test]
fn test_redis_cli_ttl_no_expiry() {
    if skip_if_unavailable() {
        return;
    }

    // Set a key without expiration
    run_redis_cli(&["SET", "noexpkey", "value"]).unwrap();

    let result = run_redis_cli(&["TTL", "noexpkey"]);
    assert!(result.is_ok(), "TTL failed: {:?}", result);
    assert_eq!(result.unwrap(), "-1");
}

#[test]
fn test_redis_cli_ttl_nonexistent() {
    if skip_if_unavailable() {
        return;
    }

    let result = run_redis_cli(&["TTL", "nonexistent_key_99999"]);
    assert!(result.is_ok(), "TTL failed: {:?}", result);
    assert_eq!(result.unwrap(), "-2");
}

#[test]
fn test_redis_cli_persist() {
    if skip_if_unavailable() {
        return;
    }

    // Set key with expiration
    run_redis_cli(&["SETEX", "persistkey", "100", "value"]).unwrap();

    // Verify TTL exists
    let result = run_redis_cli(&["TTL", "persistkey"]);
    let ttl: i64 = result.unwrap().parse().unwrap();
    assert!(ttl > 0);

    // Remove expiration
    let result = run_redis_cli(&["PERSIST", "persistkey"]);
    assert!(result.is_ok(), "PERSIST failed: {:?}", result);
    assert_eq!(result.unwrap(), "1");

    // Verify no TTL
    let result = run_redis_cli(&["TTL", "persistkey"]);
    assert_eq!(result.unwrap(), "-1");
}

#[test]
fn test_redis_cli_keys_pattern() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up and set test keys
    let _ = run_redis_cli(&["DEL", "keystest:a", "keystest:b", "keystest:c", "other"]);
    run_redis_cli(&[
        "MSET",
        "keystest:a",
        "1",
        "keystest:b",
        "2",
        "keystest:c",
        "3",
        "other",
        "4",
    ])
    .unwrap();

    let result = run_redis_cli(&["KEYS", "keystest:*"]);
    assert!(result.is_ok(), "KEYS failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("keystest:a"));
    assert!(output.contains("keystest:b"));
    assert!(output.contains("keystest:c"));
    assert!(!output.contains("other"));
}

#[test]
fn test_redis_cli_keys_single_char() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up and set test keys
    let _ = run_redis_cli(&["DEL", "k1", "k2", "k10"]);
    run_redis_cli(&["MSET", "k1", "a", "k2", "b", "k10", "c"]).unwrap();

    let result = run_redis_cli(&["KEYS", "k?"]);
    assert!(result.is_ok(), "KEYS failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("k1"));
    assert!(output.contains("k2"));
    assert!(!output.contains("k10")); // k10 has 2 chars after k
}

#[test]
fn test_redis_cli_keys_full_glob() {
    if skip_if_unavailable() {
        return;
    }

    let test_keys = [
        "globtest:hallo",
        "globtest:hello",
        "globtest:hillo",
        "globtest:item1",
        "globtest:item9",
        "globtest:lit*key",
        "globtest:litXkey",
    ];
    let mut del_args = vec!["DEL"];
    del_args.extend_from_slice(&test_keys);
    let _ = run_redis_cli(&del_args);

    run_redis_cli(&[
        "MSET",
        "globtest:hallo",
        "1",
        "globtest:hello",
        "2",
        "globtest:hillo",
        "3",
        "globtest:item1",
        "4",
        "globtest:item9",
        "5",
        "globtest:lit*key",
        "6",
        "globtest:litXkey",
        "7",
    ])
    .unwrap();

    // Character group [ae]
    let out = run_redis_cli(&["KEYS", "globtest:h[ae]llo"]).unwrap();
    assert!(out.contains("globtest:hallo"));
    assert!(out.contains("globtest:hello"));
    assert!(!out.contains("globtest:hillo"));

    // Negated group [^e]
    let out = run_redis_cli(&["KEYS", "globtest:h[^e]llo"]).unwrap();
    assert!(out.contains("globtest:hallo"));
    assert!(out.contains("globtest:hillo"));
    assert!(!out.contains("globtest:hello"));

    // Character range [0-5]
    let out = run_redis_cli(&["KEYS", "globtest:item[0-5]"]).unwrap();
    assert!(out.contains("globtest:item1"));
    assert!(!out.contains("globtest:item9"));

    // Escaped wildcard \*
    let out = run_redis_cli(&["KEYS", r"globtest:lit\*key"]).unwrap();
    assert!(out.contains("globtest:lit*key"));
    assert!(!out.contains("globtest:litXkey"));

    let _ = run_redis_cli(&del_args);
}

#[test]
fn test_redis_cli_active_expiration_basic() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up any existing test keys
    let _ = run_redis_cli(&[
        "DEL",
        "active_short1",
        "active_short2",
        "active_short3",
        "active_short4",
        "active_short5",
        "active_long1",
        "active_long2",
        "active_long3",
    ]);

    // Create 5 keys with SHORT TTL (2 seconds)
    for i in 1..=5 {
        let key = format!("active_short{}", i);
        let value = format!("short_value{}", i);
        let result = run_redis_cli(&["SETEX", &key, "2", &value]);
        assert!(result.is_ok(), "SETEX failed for {}: {:?}", key, result);
    }

    // Create 3 keys with LONG TTL (60 seconds)
    for i in 1..=3 {
        let key = format!("active_long{}", i);
        let value = format!("long_value{}", i);
        let result = run_redis_cli(&["SETEX", &key, "60", &value]);
        assert!(result.is_ok(), "SETEX failed for {}: {:?}", key, result);
    }

    // Verify all 8 keys exist
    let result = run_redis_cli(&["KEYS", "active_*"]);
    assert!(result.is_ok(), "KEYS failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("active_short1"), "Missing active_short1");
    assert!(output.contains("active_short2"), "Missing active_short2");
    assert!(output.contains("active_short3"), "Missing active_short3");
    assert!(output.contains("active_short4"), "Missing active_short4");
    assert!(output.contains("active_short5"), "Missing active_short5");
    assert!(output.contains("active_long1"), "Missing active_long1");
    assert!(output.contains("active_long2"), "Missing active_long2");
    assert!(output.contains("active_long3"), "Missing active_long3");

    // Wait for short TTL to expire + buffer for background task
    // (2 seconds TTL + 1 second buffer = ~30 background task cycles at 100ms)
    std::thread::sleep(std::time::Duration::from_secs(3));

    // Verify short-TTL keys are gone (actively expired by background task)
    let result = run_redis_cli(&["KEYS", "active_short*"]);
    assert!(result.is_ok(), "KEYS failed: {:?}", result);
    let output = result.unwrap();
    assert!(
        output.is_empty() || output == "1)" || !output.contains("active_short"),
        "Expected short-TTL keys to be expired, but found: {}",
        output
    );

    // Verify long-TTL keys still exist
    let result = run_redis_cli(&["KEYS", "active_long*"]);
    assert!(result.is_ok(), "KEYS failed: {:?}", result);
    let output = result.unwrap();
    assert!(
        output.contains("active_long1"),
        "active_long1 should still exist"
    );
    assert!(
        output.contains("active_long2"),
        "active_long2 should still exist"
    );
    assert!(
        output.contains("active_long3"),
        "active_long3 should still exist"
    );

    // Clean up remaining keys
    let _ = run_redis_cli(&["DEL", "active_long1", "active_long2", "active_long3"]);
}

#[test]
fn test_redis_cli_active_expiration_without_access() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up any existing test keys
    let _ = run_redis_cli(&["DEL", "noaccess1", "noaccess2", "noaccess3"]);

    // Create 3 keys with SHORT TTL (2 seconds)
    for i in 1..=3 {
        let key = format!("noaccess{}", i);
        let value = format!("value{}", i);
        let result = run_redis_cli(&["SETEX", &key, "2", &value]);
        assert!(result.is_ok(), "SETEX failed for {}: {:?}", key, result);
    }

    // Verify keys were created (using KEYS, not GET)
    let result = run_redis_cli(&["KEYS", "noaccess*"]);
    assert!(result.is_ok(), "KEYS failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("noaccess1"), "Missing noaccess1");
    assert!(output.contains("noaccess2"), "Missing noaccess2");
    assert!(output.contains("noaccess3"), "Missing noaccess3");

    // CRITICAL: Do NOT access these keys with GET
    // This ensures deletion is via active expiration, not lazy deletion

    // Wait for TTL to expire + buffer for background task
    std::thread::sleep(std::time::Duration::from_secs(3));

    // Verify keys are gone WITHOUT having accessed them
    // This proves active expiration (background task) deleted them
    let result = run_redis_cli(&["KEYS", "noaccess*"]);
    assert!(result.is_ok(), "KEYS failed: {:?}", result);
    let output = result.unwrap();
    assert!(
        output.is_empty() || output == "1)" || !output.contains("noaccess"),
        "Expected keys to be actively expired without access, but found: {}",
        output
    );
}

// Phase 4 integration tests - Data Structures

#[test]
fn test_redis_cli_list_operations() {
    if skip_if_unavailable() {
        return;
    }

    // Clean up
    let _ = run_redis_cli(&["DEL", "intlist"]);

    // LPUSH
    let result = run_redis_cli(&["LPUSH", "intlist", "a", "b", "c"]);
    assert!(result.is_ok(), "LPUSH failed: {:?}", result);
    assert_eq!(result.unwrap(), "3");

    // LRANGE full list (LPUSH a b c => [c, b, a])
    let result = run_redis_cli(&["LRANGE", "intlist", "0", "-1"]);
    assert!(result.is_ok(), "LRANGE failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("c"), "Expected 'c' in output: {}", output);
    assert!(output.contains("b"), "Expected 'b' in output: {}", output);
    assert!(output.contains("a"), "Expected 'a' in output: {}", output);

    // LLEN
    let result = run_redis_cli(&["LLEN", "intlist"]);
    assert!(result.is_ok(), "LLEN failed: {:?}", result);
    assert_eq!(result.unwrap(), "3");

    // LPOP
    let result = run_redis_cli(&["LPOP", "intlist"]);
    assert!(result.is_ok(), "LPOP failed: {:?}", result);
    assert_eq!(result.unwrap(), "c");

    // RPOP
    let result = run_redis_cli(&["RPOP", "intlist"]);
    assert!(result.is_ok(), "RPOP failed: {:?}", result);
    assert_eq!(result.unwrap(), "a");

    // LLEN after pops
    let result = run_redis_cli(&["LLEN", "intlist"]);
    assert_eq!(result.unwrap(), "1");

    // Clean up
    let _ = run_redis_cli(&["DEL", "intlist"]);
}

#[test]
fn test_redis_cli_rpush_and_lrange() {
    if skip_if_unavailable() {
        return;
    }

    let _ = run_redis_cli(&["DEL", "rpushlist"]);

    // RPUSH
    let result = run_redis_cli(&["RPUSH", "rpushlist", "x", "y", "z"]);
    assert_eq!(result.unwrap(), "3");

    // LRANGE partial
    let result = run_redis_cli(&["LRANGE", "rpushlist", "0", "1"]);
    assert!(result.is_ok(), "LRANGE failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("x"));
    assert!(output.contains("y"));

    let _ = run_redis_cli(&["DEL", "rpushlist"]);
}

#[test]
fn test_redis_cli_set_operations() {
    if skip_if_unavailable() {
        return;
    }

    let _ = run_redis_cli(&["DEL", "intset"]);

    // SADD
    let result = run_redis_cli(&["SADD", "intset", "a", "b", "c"]);
    assert!(result.is_ok(), "SADD failed: {:?}", result);
    assert_eq!(result.unwrap(), "3");

    // SADD duplicates
    let result = run_redis_cli(&["SADD", "intset", "b", "d"]);
    assert_eq!(result.unwrap(), "1"); // Only 'd' is new

    // SCARD
    let result = run_redis_cli(&["SCARD", "intset"]);
    assert_eq!(result.unwrap(), "4");

    // SISMEMBER
    let result = run_redis_cli(&["SISMEMBER", "intset", "a"]);
    assert_eq!(result.unwrap(), "1");

    let result = run_redis_cli(&["SISMEMBER", "intset", "z"]);
    assert_eq!(result.unwrap(), "0");

    // SMEMBERS
    let result = run_redis_cli(&["SMEMBERS", "intset"]);
    assert!(result.is_ok(), "SMEMBERS failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("a"));
    assert!(output.contains("b"));
    assert!(output.contains("c"));
    assert!(output.contains("d"));

    // SREM
    let result = run_redis_cli(&["SREM", "intset", "a", "c"]);
    assert_eq!(result.unwrap(), "2");

    let result = run_redis_cli(&["SCARD", "intset"]);
    assert_eq!(result.unwrap(), "2");

    let _ = run_redis_cli(&["DEL", "intset"]);
}

#[test]
fn test_redis_cli_hash_operations() {
    if skip_if_unavailable() {
        return;
    }

    let _ = run_redis_cli(&["DEL", "inthash"]);

    // HSET
    let result = run_redis_cli(&["HSET", "inthash", "name", "alice", "age", "30"]);
    assert!(result.is_ok(), "HSET failed: {:?}", result);
    assert_eq!(result.unwrap(), "2");

    // HGET
    let result = run_redis_cli(&["HGET", "inthash", "name"]);
    assert_eq!(result.unwrap(), "alice");

    let result = run_redis_cli(&["HGET", "inthash", "age"]);
    assert_eq!(result.unwrap(), "30");

    // HGET nonexistent field
    let result = run_redis_cli(&["HGET", "inthash", "nonexistent"]);
    let output = result.unwrap();
    assert!(output.is_empty() || output == "(nil)");

    // HLEN
    let result = run_redis_cli(&["HLEN", "inthash"]);
    assert_eq!(result.unwrap(), "2");

    // HSET update existing field
    let result = run_redis_cli(&["HSET", "inthash", "age", "31"]);
    assert_eq!(result.unwrap(), "0"); // No new fields

    let result = run_redis_cli(&["HGET", "inthash", "age"]);
    assert_eq!(result.unwrap(), "31");

    // HGETALL
    let result = run_redis_cli(&["HGETALL", "inthash"]);
    assert!(result.is_ok(), "HGETALL failed: {:?}", result);
    let output = result.unwrap();
    assert!(output.contains("name"));
    assert!(output.contains("alice"));
    assert!(output.contains("age"));
    assert!(output.contains("31"));

    // HDEL
    let result = run_redis_cli(&["HDEL", "inthash", "name"]);
    assert_eq!(result.unwrap(), "1");

    let result = run_redis_cli(&["HLEN", "inthash"]);
    assert_eq!(result.unwrap(), "1");

    let _ = run_redis_cli(&["DEL", "inthash"]);
}

#[test]
fn test_redis_cli_wrongtype_error() {
    if skip_if_unavailable() {
        return;
    }

    let _ = run_redis_cli(&["DEL", "wtkey"]);

    // Set a string key
    run_redis_cli(&["SET", "wtkey", "hello"]).unwrap();

    // Try list operation on string key
    let result = run_redis_cli(&["LPUSH", "wtkey", "x"]);
    let output = result.unwrap();
    assert!(
        output.contains("WRONGTYPE"),
        "Expected WRONGTYPE error, got: {}",
        output
    );

    // Try set operation on string key
    let result = run_redis_cli(&["SADD", "wtkey", "x"]);
    let output = result.unwrap();
    assert!(
        output.contains("WRONGTYPE"),
        "Expected WRONGTYPE error, got: {}",
        output
    );

    // Try hash operation on string key
    let result = run_redis_cli(&["HSET", "wtkey", "f", "v"]);
    let output = result.unwrap();
    assert!(
        output.contains("WRONGTYPE"),
        "Expected WRONGTYPE error, got: {}",
        output
    );

    // Try sorted set operation on string key
    let result = run_redis_cli(&["ZADD", "wtkey", "1.0", "x"]);
    let output = result.unwrap();
    assert!(
        output.contains("WRONGTYPE"),
        "Expected WRONGTYPE error, got: {}",
        output
    );

    let _ = run_redis_cli(&["DEL", "wtkey"]);
}

// Phase 4.5 integration tests - Sorted Sets

#[test]
fn test_redis_cli_sorted_set_operations() {
    if skip_if_unavailable() {
        return;
    }

    let _ = run_redis_cli(&["DEL", "intzset"]);

    // ZADD with score tie ("alice" and "carol" both at 10)
    let result = run_redis_cli(&[
        "ZADD", "intzset", "20.5", "bob", "10", "carol", "10", "alice",
    ]);
    assert!(result.is_ok(), "ZADD failed: {:?}", result);
    assert_eq!(result.unwrap(), "3");

    // ZADD score update on existing member returns 0 newly added
    let result = run_redis_cli(&["ZADD", "intzset", "30", "bob"]);
    assert_eq!(result.unwrap(), "0");

    // ZCARD
    let result = run_redis_cli(&["ZCARD", "intzset"]);
    assert_eq!(result.unwrap(), "3");

    // ZSCORE (present and missing)
    assert_eq!(
        run_redis_cli(&["ZSCORE", "intzset", "alice"]).unwrap(),
        "10"
    );
    assert_eq!(run_redis_cli(&["ZSCORE", "intzset", "bob"]).unwrap(), "30");
    let missing_score = run_redis_cli(&["ZSCORE", "intzset", "ghost"]).unwrap();
    assert!(missing_score.is_empty() || missing_score == "(nil)");

    // ZRANK (0-based ascending with lexicographical tie-breaking)
    assert_eq!(run_redis_cli(&["ZRANK", "intzset", "alice"]).unwrap(), "0");
    assert_eq!(run_redis_cli(&["ZRANK", "intzset", "carol"]).unwrap(), "1");
    assert_eq!(run_redis_cli(&["ZRANK", "intzset", "bob"]).unwrap(), "2");
    let missing_rank = run_redis_cli(&["ZRANK", "intzset", "ghost"]).unwrap();
    assert!(missing_rank.is_empty() || missing_rank == "(nil)");

    // ZRANGE full and negative slice
    let full_out = run_redis_cli(&["ZRANGE", "intzset", "0", "-1"]).unwrap();
    let full_lines: Vec<&str> = full_out.lines().collect();
    assert_eq!(full_lines.len(), 3);
    assert!(full_lines[0].contains("alice"));
    assert!(full_lines[1].contains("carol"));
    assert!(full_lines[2].contains("bob"));

    let tail_out = run_redis_cli(&["ZRANGE", "intzset", "-2", "-1"]).unwrap();
    let tail_lines: Vec<&str> = tail_out.lines().collect();
    assert_eq!(tail_lines.len(), 2);
    assert!(tail_lines[0].contains("carol"));
    assert!(tail_lines[1].contains("bob"));

    // Negative stop resolving before index 0 returns empty
    let empty_range = run_redis_cli(&["ZRANGE", "intzset", "0", "-10"]).unwrap();
    assert!(empty_range.is_empty() || empty_range == "(empty array)");

    // String GET against Sorted Set key returns WRONGTYPE
    let wrongtype_out = run_redis_cli(&["GET", "intzset"]).unwrap();
    assert!(
        wrongtype_out.contains("WRONGTYPE"),
        "Expected WRONGTYPE, got: {}",
        wrongtype_out
    );

    // ZREM partial, then empty -> auto-deletes key
    assert_eq!(
        run_redis_cli(&["ZREM", "intzset", "carol", "ghost"]).unwrap(),
        "1"
    );
    assert_eq!(run_redis_cli(&["ZCARD", "intzset"]).unwrap(), "2");

    assert_eq!(
        run_redis_cli(&["ZREM", "intzset", "alice", "bob"]).unwrap(),
        "2"
    );
    assert_eq!(run_redis_cli(&["ZCARD", "intzset"]).unwrap(), "0");
    assert!(
        !run_redis_cli(&["KEYS", "intzset"])
            .unwrap()
            .contains("intzset")
    );
}

#[test]
fn test_tcp_sorted_set_wire_protocol() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    let Ok(mut stream) = TcpStream::connect("127.0.0.1:6379") else {
        eprintln!("Server not running on 127.0.0.1:6379, skipping TCP wire test");
        return;
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();

    let mut send_inline = |cmd: &str| -> String {
        stream.write_all(cmd.as_bytes()).unwrap();
        let mut buf = [0u8; 512];
        let n = stream.read(&mut buf).unwrap();
        String::from_utf8(buf[..n].to_vec()).unwrap()
    };

    let _ = send_inline("DEL tcp_zset tcp_str\r\n");

    assert_eq!(
        send_inline("ZADD tcp_zset 20.5 bob 10 carol 10 alice\r\n"),
        ":3\r\n"
    );
    assert_eq!(send_inline("ZADD tcp_zset 30 bob\r\n"), ":0\r\n");
    assert_eq!(send_inline("ZCARD tcp_zset\r\n"), ":3\r\n");
    assert_eq!(send_inline("ZSCORE tcp_zset alice\r\n"), "$2\r\n10\r\n");
    assert_eq!(send_inline("ZSCORE tcp_zset ghost\r\n"), "$-1\r\n");
    assert_eq!(send_inline("ZRANK tcp_zset carol\r\n"), ":1\r\n");
    assert_eq!(send_inline("ZRANK tcp_zset ghost\r\n"), "$-1\r\n");
    assert_eq!(
        send_inline("ZRANGE tcp_zset 0 -1\r\n"),
        "*3\r\n$5\r\nalice\r\n$5\r\ncarol\r\n$3\r\nbob\r\n"
    );
    assert_eq!(send_inline("ZRANGE tcp_zset 0 -10\r\n"), "*0\r\n");

    assert_eq!(send_inline("SET tcp_str plain\r\n"), "+OK\r\n");
    assert!(send_inline("ZCARD tcp_str\r\n").starts_with("-WRONGTYPE"));

    assert_eq!(send_inline("ZREM tcp_zset alice bob carol\r\n"), ":3\r\n");
    assert_eq!(send_inline("ZCARD tcp_zset\r\n"), ":0\r\n");

    let _ = send_inline("DEL tcp_str\r\n");
}
