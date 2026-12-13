use anyhow::Result;

use super::Command;
use super::parse::{parse_key_and_bytes, parse_key_and_many_bytes, parse_key_only};
use crate::resp::RespValue;

/// Parses `SADD key member [member ...]`.
pub fn parse_sadd(args: &[RespValue]) -> Result<Command> {
    parse_key_and_many_bytes(args, "sadd", Command::SAdd)
}

/// Parses `SREM key member [member ...]`.
pub fn parse_srem(args: &[RespValue]) -> Result<Command> {
    parse_key_and_many_bytes(args, "srem", Command::SRem)
}

/// Parses `SMEMBERS key`.
pub fn parse_smembers(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "smembers", Command::SMembers)
}

/// Parses `SISMEMBER key member`.
pub fn parse_sismember(args: &[RespValue]) -> Result<Command> {
    parse_key_and_bytes(args, "sismember", Command::SIsMember)
}

/// Parses `SCARD key`.
pub fn parse_scard(args: &[RespValue]) -> Result<Command> {
    parse_key_only(args, "scard", Command::SCard)
}
