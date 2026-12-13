use anyhow::Result;

use super::Command;
use super::parse::{parse_key_and_many_bytes, parse_key_and_range, parse_key_only};
use crate::resp::RespValue;

/// Parses `LPUSH key element [element ...]`.
pub fn parse_lpush(args: &[RespValue]) -> Result<Command> {
    parse_key_and_many_bytes(args, "lpush", Command::LPush)
}

/// Parses `RPUSH key element [element ...]`.
pub fn parse_rpush(args: &[RespValue]) -> Result<Command> {
    parse_key_and_many_bytes(args, "rpush", Command::RPush)
}

/// Parses `LPOP key`.
pub fn parse_lpop(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "lpop", Command::LPop)
}

/// Parses `RPOP key`.
pub fn parse_rpop(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "rpop", Command::RPop)
}

/// Parses `LRANGE key start stop`.
pub fn parse_lrange(args: &[RespValue]) -> Result<Command> {
    parse_key_and_range(args, "lrange", Command::LRange)
}

/// Parses `LLEN key`.
pub fn parse_llen(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "llen", Command::LLen)
}
