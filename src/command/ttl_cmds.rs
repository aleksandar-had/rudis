use anyhow::Result;

use super::Command;
use super::parse::{check_arity, extract_bulk_string, extract_integer, parse_key_only};
use crate::resp::RespValue;

/// Parses `EXPIRE key seconds`.
pub fn parse_expire(args: &[RespValue]) -> Result<Command> {
    check_arity(args, 2, "expire")?;
    let key = extract_bulk_string(&args[0])?;
    let seconds = extract_integer(&args[1])?;
    Ok(Command::Expire(key, seconds))
}

/// Parses `TTL key`.
pub fn parse_ttl(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "ttl", Command::Ttl)
}

/// Parses `PERSIST key`.
pub fn parse_persist(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "persist", Command::Persist)
}

/// Parses `KEYS pattern`.
pub fn parse_keys(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "keys", Command::Keys)
}
