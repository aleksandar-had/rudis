use super::parse::{extract_bulk_bytes, extract_bulk_string, extract_float, extract_integer};
use crate::{command::Command, resp::RespValue};
use anyhow::{Result, anyhow};

pub fn parse_zadd(args: &[RespValue]) -> Result<Command> {
    // args = [key, score, member, ...] — total must be odd (key + even field-value pairs)
    if args.len() < 3 || args.len().is_multiple_of(2) {
        return Err(anyhow!("ERR wrong number of arguments for 'zadd' command"));
    }
    let key = extract_bulk_string(&args[0])?;
    let mut pairs = Vec::new();
    for chunk in args[1..].chunks(2) {
        let score = extract_float(&chunk[0])?;
        let member = extract_bulk_bytes(&chunk[1])?;
        pairs.push((score, member));
    }
    Ok(Command::ZAdd(key, pairs))
}

pub fn parse_zrem(args: &[RespValue]) -> Result<Command> {
    // args = [key, member, ...]
    if args.len() < 2 {
        return Err(anyhow!("ERR wrong number of arguments for 'zrem' command"));
    }
    let key = extract_bulk_string(&args[0])?;
    let members: Result<Vec<Vec<u8>>> = args[1..].iter().map(extract_bulk_bytes).collect();
    Ok(Command::ZRem(key, members?))
}

pub fn parse_zcard(args: &[RespValue]) -> Result<Command> {
    // args = [key]
    if args.len() != 1 {
        return Err(anyhow!("ERR wrong number of arguments for 'zcard' command"));
    }
    let key = extract_bulk_string(&args[0])?;

    Ok(Command::ZCard(key))
}
pub fn parse_zrange(args: &[RespValue]) -> Result<Command> {
    // args = [key, start, stop]
    if args.len() != 3 {
        return Err(anyhow!(
            "ERR wrong number of arguments for 'zrange' command"
        ));
    }
    let key = extract_bulk_string(&args[0])?;
    let start = extract_integer(&args[1])?;
    let stop = extract_integer(&args[2])?;

    Ok(Command::ZRange(key, start, stop))
}
pub fn parse_zrank(args: &[RespValue]) -> Result<Command> {
    // args = [key, member]
    if args.len() != 2 {
        return Err(anyhow!("ERR wrong number of arguments for 'zrank' command"));
    }
    let key = extract_bulk_string(&args[0])?;
    let member = extract_bulk_bytes(&args[1])?;

    Ok(Command::ZRank(key, member))
}
pub fn parse_zscore(args: &[RespValue]) -> Result<Command> {
    // args = [key, member]
    if args.len() != 2 {
        return Err(anyhow!(
            "ERR wrong number of arguments for 'zscore' command"
        ));
    }
    let key = extract_bulk_string(&args[0])?;
    let member = extract_bulk_bytes(&args[1])?;

    Ok(Command::ZScore(key, member))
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
    fn parse_zadd_single_multiple_and_infinite_scores() {
        let cmd = Command::from_resp(make_cmd(&[
            b"zadd", b"scores", b"10.5", b"alice", b"-inf", b"min", b"+inf", b"max",
        ]))
        .unwrap();

        assert_eq!(
            cmd,
            Command::ZAdd(
                "scores".to_string(),
                vec![
                    (10.5, b"alice".to_vec()),
                    (f64::NEG_INFINITY, b"min".to_vec()),
                    (f64::INFINITY, b"max".to_vec()),
                ]
            )
        );
    }

    #[test]
    fn parse_zadd_rejects_wrong_arity_and_invalid_or_nan_scores() {
        for bad_arity in [
            &[b"ZADD".as_slice()][..],
            &[b"ZADD", b"k"],
            &[b"ZADD", b"k", b"1.0"],
            &[b"ZADD", b"k", b"1.0", b"a", b"2.0"],
        ] {
            let err = Command::from_resp(make_cmd(bad_arity)).unwrap_err();
            assert_eq!(
                err.to_string(),
                "ERR wrong number of arguments for 'zadd' command"
            );
        }

        for bad_score in [b"abc".as_slice(), b"nan", b"NaN", b"-nan", b" 1.5 "] {
            let err =
                Command::from_resp(make_cmd(&[b"ZADD", b"k", bad_score, b"alice"])).unwrap_err();
            assert_eq!(err.to_string(), "ERR value is not a valid float");
        }
    }

    #[test]
    fn parse_zrange_zrank_zscore_zcard_and_arity_errors() {
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANGE", b"k", b"0", b"-1"])).unwrap(),
            Command::ZRange("k".to_string(), 0, -1)
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANK", b"k", b"alice"])).unwrap(),
            Command::ZRank("k".to_string(), b"alice".to_vec())
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZSCORE", b"k", b"alice"])).unwrap(),
            Command::ZScore("k".to_string(), b"alice".to_vec())
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZCARD", b"k"])).unwrap(),
            Command::ZCard("k".to_string())
        );

        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANGE", b"k", b"0"]))
                .unwrap_err()
                .to_string(),
            "ERR wrong number of arguments for 'zrange' command"
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANGE", b"k", b"bad", b"1"]))
                .unwrap_err()
                .to_string(),
            "ERR value is not an integer or out of range"
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANK", b"k"]))
                .unwrap_err()
                .to_string(),
            "ERR wrong number of arguments for 'zrank' command"
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZSCORE", b"k"]))
                .unwrap_err()
                .to_string(),
            "ERR wrong number of arguments for 'zscore' command"
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZCARD", b"k", b"extra"]))
                .unwrap_err()
                .to_string(),
            "ERR wrong number of arguments for 'zcard' command"
        );
    }

    #[tokio::test]
    async fn execute_zset_commands_returns_expected_resp_values() {
        let store = Store::new();

        let add_resp = Command::from_resp(make_cmd(&[
            b"ZADD", b"board", b"20.5", b"bob", b"10", b"alice", b"inf", b"top",
        ]))
        .unwrap()
        .execute(&store)
        .await;
        assert_eq!(add_resp, RespValue::Integer(3));

        // Score update returns 0 newly added members.
        let update_resp = Command::from_resp(make_cmd(&[b"ZADD", b"board", b"5", b"bob"]))
            .unwrap()
            .execute(&store)
            .await;
        assert_eq!(update_resp, RespValue::Integer(0));

        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZCARD", b"board"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::Integer(3)
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZCARD", b"missing"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::Integer(0)
        );

        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANGE", b"board", b"0", b"-1"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::Array(Some(vec![
                RespValue::BulkString(Some(b"bob".to_vec())),
                RespValue::BulkString(Some(b"alice".to_vec())),
                RespValue::BulkString(Some(b"top".to_vec())),
            ]))
        );

        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANK", b"board", b"alice"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::Integer(1)
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZRANK", b"board", b"ghost"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::BulkString(None)
        );

        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZSCORE", b"board", b"alice"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::BulkString(Some(b"10".to_vec()))
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZSCORE", b"board", b"top"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::BulkString(Some(b"inf".to_vec()))
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZSCORE", b"board", b"ghost"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::BulkString(None)
        );

        // WRONGTYPE when targeting a String key.
        Command::from_resp(make_cmd(&[b"SET", b"plain", b"val"]))
            .unwrap()
            .execute(&store)
            .await;
        match Command::from_resp(make_cmd(&[b"ZCARD", b"plain"]))
            .unwrap()
            .execute(&store)
            .await
        {
            RespValue::Error(msg) => assert!(msg.starts_with("WRONGTYPE")),
            other => panic!("expected WRONGTYPE error, got {:?}", other),
        }

        // ZREM removes members and returns removed count.
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZREM", b"board", b"alice", b"ghost"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::Integer(1)
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZCARD", b"board"]))
                .unwrap()
                .execute(&store)
                .await,
            RespValue::Integer(2)
        );
    }

    #[test]
    fn parse_zrem_and_arity_errors() {
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZREM", b"k", b"a", b"b"])).unwrap(),
            Command::ZRem("k".to_string(), vec![b"a".to_vec(), b"b".to_vec()])
        );
        assert_eq!(
            Command::from_resp(make_cmd(&[b"ZREM", b"k"]))
                .unwrap_err()
                .to_string(),
            "ERR wrong number of arguments for 'zrem' command"
        );
    }
}
