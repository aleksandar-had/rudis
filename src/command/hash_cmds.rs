use anyhow::{Result, anyhow};

use super::Command;
use super::parse::{
    extract_bulk_bytes, extract_bulk_string, parse_key_and_bytes, parse_key_and_many_bytes,
    parse_key_only,
};
use crate::resp::RespValue;

/// Parses `HSET key field value [field value ...]`.
pub fn parse_hset(args: &[RespValue]) -> Result<Command> {
    // args = [key, field1, value1, ...] — total must be odd (key + even field-value pairs)
    if args.len() < 3 || args.len().is_multiple_of(2) {
        return Err(anyhow!("ERR wrong number of arguments for 'hset' command"));
    }
    let key = extract_bulk_string(&args[0])?;
    let mut pairs = Vec::with_capacity((args.len() - 1) / 2);
    for chunk in args[1..].chunks(2) {
        let field = extract_bulk_bytes(&chunk[0])?;
        let value = extract_bulk_bytes(&chunk[1])?;
        pairs.push((field, value));
    }
    Ok(Command::HSet(key, pairs))
}

/// Parses `HGET key field`.
pub fn parse_hget(args: &[RespValue]) -> Result<Command> {
    parse_key_and_bytes(args, "hget", Command::HGet)
}

/// Parses `HDEL key field [field ...]`.
pub fn parse_hdel(args: &[RespValue]) -> Result<Command> {
    parse_key_and_many_bytes(args, "hdel", Command::HDel)
}

/// Parses `HGETALL key`.
pub fn parse_hgetall(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "hgetall", Command::HGetAll)
}

/// Parses `HLEN key`.
pub fn parse_hlen(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "hlen", Command::HLen)
}
