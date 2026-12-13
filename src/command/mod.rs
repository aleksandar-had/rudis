mod hash_cmds;
mod list_cmds;
mod parse;
mod set_cmds;
mod string_cmds;
mod ttl_cmds;
mod zset_cmds;

use crate::resp::RespValue;
use crate::store::Store;
use anyhow::{Result, anyhow};
use parse::extract_bulk_string;

/// Parsed Redis command ready for execution against a `Store`.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Ping(Option<String>),
    Get(String),
    Set(String, Vec<u8>),
    Del(Vec<String>),
    SetNx(String, Vec<u8>),
    SetEx(String, u64, Vec<u8>),
    Incr(String),
    Decr(String),
    IncrBy(String, i64),
    DecrBy(String, i64),
    MGet(Vec<String>),
    MSet(Vec<(String, Vec<u8>)>),
    Expire(String, i64),
    Ttl(String),
    Persist(String),
    Keys(String),
    // List commands
    LPush(String, Vec<Vec<u8>>),
    RPush(String, Vec<Vec<u8>>),
    LPop(String),
    RPop(String),
    LRange(String, i64, i64),
    LLen(String),
    // Set commands
    SAdd(String, Vec<Vec<u8>>),
    SRem(String, Vec<Vec<u8>>),
    SMembers(String),
    SIsMember(String, Vec<u8>),
    SCard(String),
    // Hash commands
    HSet(String, Vec<(Vec<u8>, Vec<u8>)>),
    HGet(String, Vec<u8>),
    HDel(String, Vec<Vec<u8>>),
    HGetAll(String),
    HLen(String),
    // Ordered Set (ZSet) commands
    ZAdd(String, Vec<(f64, Vec<u8>)>),
    ZRem(String, Vec<Vec<u8>>),
    ZRange(String, i64, i64),
    ZRank(String, Vec<u8>),
    ZScore(String, Vec<u8>),
    ZCard(String),
}

impl Command {
    /// Parses a RESP array frame into a typed `Command`.
    pub fn from_resp(value: RespValue) -> Result<Self> {
        match value {
            RespValue::Array(Some(elements)) if !elements.is_empty() => {
                let cmd_name = extract_bulk_string(&elements[0])?;
                let args = &elements[1..];

                match cmd_name.to_uppercase().as_str() {
                    "PING" => string_cmds::parse_ping(args),
                    "GET" => string_cmds::parse_get(args),
                    "SET" => string_cmds::parse_set(args),
                    "DEL" => string_cmds::parse_del(args),
                    "SETNX" => string_cmds::parse_setnx(args),
                    "SETEX" => string_cmds::parse_setex(args),
                    "INCR" => string_cmds::parse_incr(args),
                    "DECR" => string_cmds::parse_decr(args),
                    "INCRBY" => string_cmds::parse_incrby(args),
                    "DECRBY" => string_cmds::parse_decrby(args),
                    "MGET" => string_cmds::parse_mget(args),
                    "MSET" => string_cmds::parse_mset(args),
                    "EXPIRE" => ttl_cmds::parse_expire(args),
                    "TTL" => ttl_cmds::parse_ttl(args),
                    "PERSIST" => ttl_cmds::parse_persist(args),
                    "KEYS" => ttl_cmds::parse_keys(args),
                    "LPUSH" => list_cmds::parse_lpush(args),
                    "RPUSH" => list_cmds::parse_rpush(args),
                    "LPOP" => list_cmds::parse_lpop(args),
                    "RPOP" => list_cmds::parse_rpop(args),
                    "LRANGE" => list_cmds::parse_lrange(args),
                    "LLEN" => list_cmds::parse_llen(args),
                    "SADD" => set_cmds::parse_sadd(args),
                    "SREM" => set_cmds::parse_srem(args),
                    "SMEMBERS" => set_cmds::parse_smembers(args),
                    "SISMEMBER" => set_cmds::parse_sismember(args),
                    "SCARD" => set_cmds::parse_scard(args),
                    "HSET" => hash_cmds::parse_hset(args),
                    "HGET" => hash_cmds::parse_hget(args),
                    "HDEL" => hash_cmds::parse_hdel(args),
                    "HGETALL" => hash_cmds::parse_hgetall(args),
                    "HLEN" => hash_cmds::parse_hlen(args),
                    "ZADD" => zset_cmds::parse_zadd(args),
                    "ZREM" => zset_cmds::parse_zrem(args),
                    "ZCARD" => zset_cmds::parse_zcard(args),
                    "ZRANGE" => zset_cmds::parse_zrange(args),
                    "ZRANK" => zset_cmds::parse_zrank(args),
                    "ZSCORE" => zset_cmds::parse_zscore(args),
                    _ => Err(anyhow!("ERR unknown command '{}'", cmd_name)),
                }
            }
            _ => Err(anyhow!("ERR expected array")),
        }
    }

    /// Executes the command against `store` and returns the RESP response value.
    pub async fn execute(&self, store: &Store) -> RespValue {
        match self {
            Command::Ping(None) => RespValue::SimpleString("PONG".to_string()),
            Command::Ping(Some(msg)) => RespValue::BulkString(Some(msg.as_bytes().to_vec())),

            Command::Get(key) => resp_bulk_opt(store.get(key).await),

            Command::Set(key, value) => {
                store.set(key.clone(), value.clone()).await;
                RespValue::SimpleString("OK".to_string())
            }

            Command::Del(keys) => RespValue::Integer(store.del(keys).await),

            Command::SetNx(key, value) => {
                let was_set = store.set_nx(key.clone(), value.clone()).await;
                RespValue::Integer(i64::from(was_set))
            }

            Command::SetEx(key, seconds, value) => {
                match store.set_ex(key.clone(), value.clone(), *seconds).await {
                    Ok(()) => RespValue::SimpleString("OK".to_string()),
                    Err(e) => RespValue::Error(e),
                }
            }

            Command::Incr(key) => resp_int(store.incr(key).await),
            Command::Decr(key) => resp_int(store.decr(key).await),
            Command::IncrBy(key, delta) => resp_int(store.incr_by(key, *delta).await),
            Command::DecrBy(key, delta) => resp_int(store.decr_by(key, *delta).await),

            Command::MGet(keys) => match store.mget(keys).await {
                Ok(values) => {
                    let resp_values = values.into_iter().map(RespValue::BulkString).collect();
                    RespValue::Array(Some(resp_values))
                }
                Err(e) => RespValue::Error(e),
            },

            Command::MSet(pairs) => {
                store.mset(pairs.clone()).await;
                RespValue::SimpleString("OK".to_string())
            }

            Command::Expire(key, seconds) => resp_int(store.expire(key, *seconds).await),
            Command::Ttl(key) => RespValue::Integer(store.ttl(key).await),
            Command::Persist(key) => RespValue::Integer(store.persist(key).await),

            Command::Keys(pattern) => {
                let keys = store.keys(pattern).await;
                let resp_values = keys
                    .into_iter()
                    .map(|k| RespValue::BulkString(Some(k.into_bytes())))
                    .collect();
                RespValue::Array(Some(resp_values))
            }

            // List commands
            Command::LPush(key, elements) => {
                resp_int(store.lpush(key.clone(), elements.clone()).await)
            }
            Command::RPush(key, elements) => {
                resp_int(store.rpush(key.clone(), elements.clone()).await)
            }
            Command::LPop(key) => resp_bulk_opt(store.lpop(key).await),
            Command::RPop(key) => resp_bulk_opt(store.rpop(key).await),
            Command::LRange(key, start, stop) => {
                resp_bulk_array(store.lrange(key, *start, *stop).await)
            }
            Command::LLen(key) => resp_int(store.llen(key).await),

            // Set commands
            Command::SAdd(key, members) => resp_int(store.sadd(key.clone(), members.clone()).await),
            Command::SRem(key, members) => resp_int(store.srem(key, members.clone()).await),
            Command::SMembers(key) => resp_bulk_array(store.smembers(key).await),
            Command::SIsMember(key, member) => resp_int(store.sismember(key, member).await),
            Command::SCard(key) => resp_int(store.scard(key).await),

            // Hash commands
            Command::HSet(key, pairs) => resp_int(store.hset(key.clone(), pairs.clone()).await),
            Command::HGet(key, field) => resp_bulk_opt(store.hget(key, field).await),
            Command::HDel(key, fields) => resp_int(store.hdel(key, fields.clone()).await),

            Command::HGetAll(key) => match store.hgetall(key).await {
                Ok(pairs) => {
                    let mut resp_values = Vec::with_capacity(pairs.len() * 2);
                    for (field, value) in pairs {
                        resp_values.push(RespValue::BulkString(Some(field)));
                        resp_values.push(RespValue::BulkString(Some(value)));
                    }
                    RespValue::Array(Some(resp_values))
                }
                Err(e) => RespValue::Error(e),
            },

            Command::HLen(key) => resp_int(store.hlen(key).await),

            // ZSet (Ordered Set) commands
            Command::ZAdd(key, entries) => resp_int(store.zadd(key.clone(), entries.clone()).await),
            Command::ZRem(key, members) => resp_int(store.zrem(key, members.clone()).await),
            Command::ZCard(key) => resp_int(store.zcard(key).await),
            Command::ZRange(key, start, stop) => {
                resp_bulk_array(store.zrange(key, *start, *stop).await)
            }
            Command::ZRank(key, member) => match store.zrank(key, member).await {
                Ok(Some(rank)) => RespValue::Integer(rank),
                Ok(None) => RespValue::BulkString(None),
                Err(e) => RespValue::Error(e),
            },
            Command::ZScore(key, member) => match store.zscore(key, member).await {
                Ok(Some(score)) => RespValue::BulkString(Some(score.to_string().into_bytes())),
                Ok(None) => RespValue::BulkString(None),
                Err(e) => RespValue::Error(e),
            },
        }
    }
}

/// Converts an integer store result into a RESP integer or error frame.
fn resp_int(res: Result<i64, String>) -> RespValue {
    match res {
        Ok(n) => RespValue::Integer(n),
        Err(e) => RespValue::Error(e),
    }
}

/// Converts an optional byte payload result into a RESP bulk string or error frame.
fn resp_bulk_opt(res: Result<Option<Vec<u8>>, String>) -> RespValue {
    match res {
        Ok(val) => RespValue::BulkString(val),
        Err(e) => RespValue::Error(e),
    }
}

/// Converts a list of byte payloads into a RESP bulk-string array or error frame.
fn resp_bulk_array(res: Result<Vec<Vec<u8>>, String>) -> RespValue {
    match res {
        Ok(items) => RespValue::Array(Some(
            items
                .into_iter()
                .map(|item| RespValue::BulkString(Some(item)))
                .collect(),
        )),
        Err(e) => RespValue::Error(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_cmd(args: &[&[u8]]) -> RespValue {
        RespValue::Array(Some(
            args.iter()
                .map(|a| RespValue::BulkString(Some(a.to_vec())))
                .collect(),
        ))
    }

    #[test]
    fn unknown_command_returns_error() {
        let resp = make_cmd(&[b"UNKNOWN"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("unknown command"));
    }

    #[test]
    fn empty_array_returns_error() {
        let resp = RespValue::Array(Some(Vec::new()));
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn null_array_returns_error() {
        let resp = RespValue::Array(None);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn non_array_input_returns_error() {
        let resp = RespValue::SimpleString("PING".to_string());
        let result = Command::from_resp(resp);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("expected array"));
    }

    #[tokio::test]
    async fn execute_decr_by_min_edge_cases() {
        let store = Store::new();

        let overflow = Command::DecrBy("zero".to_string(), i64::MIN)
            .execute(&store)
            .await;
        assert_eq!(
            overflow,
            RespValue::Error("ERR increment or decrement would overflow".to_string())
        );

        store.set("counter".to_string(), b"-1".to_vec()).await;
        let ok = Command::DecrBy("counter".to_string(), i64::MIN)
            .execute(&store)
            .await;
        assert_eq!(ok, RespValue::Integer(i64::MAX));
    }
}
