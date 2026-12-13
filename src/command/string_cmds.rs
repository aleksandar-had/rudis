use anyhow::{Result, anyhow};

use super::Command;
use super::parse::{
    check_arity, check_min_arity, extract_bulk_bytes, extract_bulk_string, extract_integer,
    parse_key_and_bytes, parse_key_only,
};
use crate::resp::RespValue;

/// Parses `PING [message]`.
pub fn parse_ping(args: &[RespValue]) -> Result<Command> {
    match args.len() {
        0 => Ok(Command::Ping(None)),
        1 => Ok(Command::Ping(Some(extract_bulk_string(&args[0])?))),
        _ => Err(anyhow!("ERR wrong number of arguments for 'ping' command")),
    }
}

/// Parses `GET key`.
pub fn parse_get(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "get", Command::Get)
}

/// Parses `SET key value`.
pub fn parse_set(args: &[RespValue]) -> Result<Command> {
    parse_key_and_bytes(args, "set", Command::Set)
}

/// Parses `DEL key [key ...]`.
pub fn parse_del(args: &[RespValue]) -> Result<Command> {
    check_min_arity(args, 1, "del")?;
    let keys: Result<Vec<String>> = args.iter().map(extract_bulk_string).collect();
    Ok(Command::Del(keys?))
}

/// Parses `SETNX key value`.
pub fn parse_setnx(args: &[RespValue]) -> Result<Command> {
    parse_key_and_bytes(args, "setnx", Command::SetNx)
}

/// Parses `SETEX key seconds value`.
pub fn parse_setex(args: &[RespValue]) -> Result<Command> {
    check_arity(args, 3, "setex")?;
    let key = extract_bulk_string(&args[0])?;
    let seconds = extract_integer(&args[1])?;
    if seconds <= 0 {
        return Err(anyhow!("ERR invalid expire time in 'setex' command"));
    }
    let value = extract_bulk_bytes(&args[2])?;
    Ok(Command::SetEx(key, seconds as u64, value))
}

/// Parses `INCR key`.
pub fn parse_incr(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "incr", Command::Incr)
}

/// Parses `DECR key`.
pub fn parse_decr(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "decr", Command::Decr)
}

/// Parses `INCRBY key delta`.
pub fn parse_incrby(args: &[RespValue]) -> Result<Command> {
    check_arity(args, 2, "incrby")?;
    let key = extract_bulk_string(&args[0])?;
    let delta = extract_integer(&args[1])?;
    Ok(Command::IncrBy(key, delta))
}

/// Parses `DECRBY key delta`.
pub fn parse_decrby(args: &[RespValue]) -> Result<Command> {
    check_arity(args, 2, "decrby")?;
    let key = extract_bulk_string(&args[0])?;
    let delta = extract_integer(&args[1])?;
    Ok(Command::DecrBy(key, delta))
}

/// Parses `MGET key [key ...]`.
pub fn parse_mget(args: &[RespValue]) -> Result<Command> {
    check_min_arity(args, 1, "mget")?;
    let keys: Result<Vec<String>> = args.iter().map(extract_bulk_string).collect();
    Ok(Command::MGet(keys?))
}

/// Parses `MSET key value [key value ...]`.
pub fn parse_mset(args: &[RespValue]) -> Result<Command> {
    if args.is_empty() || !args.len().is_multiple_of(2) {
        return Err(anyhow!("ERR wrong number of arguments for 'mset' command"));
    }
    let mut pairs = Vec::with_capacity(args.len() / 2);
    for chunk in args.chunks(2) {
        let key = extract_bulk_string(&chunk[0])?;
        let value = extract_bulk_bytes(&chunk[1])?;
        pairs.push((key, value));
    }
    Ok(Command::MSet(pairs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    fn make_cmd(args: &[&[u8]]) -> RespValue {
        RespValue::Array(Some(
            args.iter()
                .map(|a| RespValue::BulkString(Some(a.to_vec())))
                .collect(),
        ))
    }

    #[test]
    fn ping_without_args_returns_pong() {
        let resp = make_cmd(&[b"PING"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::Ping(None));
    }

    #[test]
    fn ping_with_message_echoes_message() {
        let resp = make_cmd(&[b"PING", b"hello"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::Ping(Some("hello".to_string())));
    }

    #[test]
    fn ping_is_case_insensitive() {
        for variant in &[b"ping".as_slice(), b"PING", b"Ping", b"PiNg"] {
            let resp = RespValue::Array(Some(vec![RespValue::BulkString(Some(variant.to_vec()))]));
            let cmd = Command::from_resp(resp).unwrap();
            assert_eq!(cmd, Command::Ping(None));
        }
    }

    #[test]
    fn ping_with_too_many_args_returns_error() {
        let resp = make_cmd(&[b"PING", b"arg1", b"arg2"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("wrong number of arguments")
        );
    }

    #[test]
    fn parse_get_command() {
        let resp = make_cmd(&[b"GET", b"mykey"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::Get("mykey".to_string()));
    }

    #[test]
    fn parse_get_missing_key_returns_error() {
        let resp = make_cmd(&[b"GET"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn parse_set_command() {
        let resp = make_cmd(&[b"SET", b"mykey", b"myvalue"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::Set("mykey".to_string(), b"myvalue".to_vec()));
    }

    #[test]
    fn parse_set_missing_value_returns_error() {
        let resp = make_cmd(&[b"SET", b"mykey"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn parse_del_single_key() {
        let resp = make_cmd(&[b"DEL", b"key1"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::Del(vec!["key1".to_string()]));
    }

    #[test]
    fn parse_del_multiple_keys() {
        let resp = make_cmd(&[b"DEL", b"key1", b"key2", b"key3"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(
            cmd,
            Command::Del(vec![
                "key1".to_string(),
                "key2".to_string(),
                "key3".to_string()
            ])
        );
    }

    #[test]
    fn parse_del_no_keys_returns_error() {
        let resp = make_cmd(&[b"DEL"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn parse_setnx_command() {
        let resp = make_cmd(&[b"SETNX", b"mykey", b"myvalue"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(
            cmd,
            Command::SetNx("mykey".to_string(), b"myvalue".to_vec())
        );
    }

    #[test]
    fn parse_setex_command() {
        let resp = make_cmd(&[b"SETEX", b"mykey", b"60", b"myvalue"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(
            cmd,
            Command::SetEx("mykey".to_string(), 60, b"myvalue".to_vec())
        );
    }

    #[test]
    fn parse_setex_invalid_seconds_returns_error() {
        let resp = make_cmd(&[b"SETEX", b"mykey", b"-1", b"myvalue"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn parse_incr_command() {
        let resp = make_cmd(&[b"INCR", b"counter"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::Incr("counter".to_string()));
    }

    #[test]
    fn parse_decr_command() {
        let resp = make_cmd(&[b"DECR", b"counter"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::Decr("counter".to_string()));
    }

    #[test]
    fn parse_incrby_command() {
        let resp = make_cmd(&[b"INCRBY", b"counter", b"5"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::IncrBy("counter".to_string(), 5));
    }

    #[test]
    fn parse_decrby_command() {
        let resp = make_cmd(&[b"DECRBY", b"counter", b"5"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(cmd, Command::DecrBy("counter".to_string(), 5));
    }

    #[test]
    fn parse_mget_command() {
        let resp = make_cmd(&[b"MGET", b"key1", b"key2", b"key3"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(
            cmd,
            Command::MGet(vec![
                "key1".to_string(),
                "key2".to_string(),
                "key3".to_string()
            ])
        );
    }

    #[test]
    fn parse_mget_no_keys_returns_error() {
        let resp = make_cmd(&[b"MGET"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn parse_mset_command() {
        let resp = make_cmd(&[b"MSET", b"key1", b"value1", b"key2", b"value2"]);
        let cmd = Command::from_resp(resp).unwrap();
        assert_eq!(
            cmd,
            Command::MSet(vec![
                ("key1".to_string(), b"value1".to_vec()),
                ("key2".to_string(), b"value2".to_vec()),
            ])
        );
    }

    #[test]
    fn parse_mset_odd_args_returns_error() {
        let resp = make_cmd(&[b"MSET", b"key1", b"value1", b"key2"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[test]
    fn parse_mset_no_args_returns_error() {
        let resp = make_cmd(&[b"MSET"]);
        let result = Command::from_resp(resp);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn execute_ping() {
        let store = Store::new();
        let cmd = Command::Ping(None);
        assert_eq!(
            cmd.execute(&store).await,
            RespValue::SimpleString("PONG".to_string())
        );
    }

    #[tokio::test]
    async fn execute_ping_with_message() {
        let store = Store::new();
        let cmd = Command::Ping(Some("hello".to_string()));
        assert_eq!(
            cmd.execute(&store).await,
            RespValue::BulkString(Some(b"hello".to_vec()))
        );
    }

    #[tokio::test]
    async fn execute_set_get() {
        let store = Store::new();

        let set_cmd = Command::Set("key".to_string(), b"value".to_vec());
        assert_eq!(
            set_cmd.execute(&store).await,
            RespValue::SimpleString("OK".to_string())
        );

        let get_cmd = Command::Get("key".to_string());
        assert_eq!(
            get_cmd.execute(&store).await,
            RespValue::BulkString(Some(b"value".to_vec()))
        );
    }

    #[tokio::test]
    async fn execute_get_nonexistent() {
        let store = Store::new();
        let cmd = Command::Get("nonexistent".to_string());
        assert_eq!(cmd.execute(&store).await, RespValue::BulkString(None));
    }

    #[tokio::test]
    async fn execute_del() {
        let store = Store::new();
        store.set("key1".to_string(), b"value1".to_vec()).await;
        store.set("key2".to_string(), b"value2".to_vec()).await;

        let cmd = Command::Del(vec!["key1".to_string(), "key3".to_string()]);
        assert_eq!(cmd.execute(&store).await, RespValue::Integer(1));
    }

    #[tokio::test]
    async fn execute_setnx() {
        let store = Store::new();

        let cmd = Command::SetNx("key".to_string(), b"value1".to_vec());
        assert_eq!(cmd.execute(&store).await, RespValue::Integer(1));

        let cmd = Command::SetNx("key".to_string(), b"value2".to_vec());
        assert_eq!(cmd.execute(&store).await, RespValue::Integer(0));
    }

    #[tokio::test]
    async fn execute_incr_decr() {
        let store = Store::new();

        let cmd = Command::Incr("counter".to_string());
        assert_eq!(cmd.execute(&store).await, RespValue::Integer(1));

        let cmd = Command::IncrBy("counter".to_string(), 5);
        assert_eq!(cmd.execute(&store).await, RespValue::Integer(6));

        let cmd = Command::Decr("counter".to_string());
        assert_eq!(cmd.execute(&store).await, RespValue::Integer(5));

        let cmd = Command::DecrBy("counter".to_string(), 3);
        assert_eq!(cmd.execute(&store).await, RespValue::Integer(2));
    }

    #[tokio::test]
    async fn execute_mget_mset() {
        let store = Store::new();

        let cmd = Command::MSet(vec![
            ("key1".to_string(), b"value1".to_vec()),
            ("key2".to_string(), b"value2".to_vec()),
        ]);
        assert_eq!(
            cmd.execute(&store).await,
            RespValue::SimpleString("OK".to_string())
        );

        let cmd = Command::MGet(vec![
            "key1".to_string(),
            "key2".to_string(),
            "key3".to_string(),
        ]);
        assert_eq!(
            cmd.execute(&store).await,
            RespValue::Array(Some(vec![
                RespValue::BulkString(Some(b"value1".to_vec())),
                RespValue::BulkString(Some(b"value2".to_vec())),
                RespValue::BulkString(None),
            ]))
        );
    }
}
