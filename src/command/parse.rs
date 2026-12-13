use anyhow::{Result, anyhow};

use super::Command;
use crate::resp::RespValue;

/// Extracts a UTF-8 string from a bulk or simple string RESP value.
pub fn extract_bulk_string(value: &RespValue) -> Result<String> {
    match value {
        RespValue::BulkString(Some(bytes)) => std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|e| anyhow!("Invalid UTF-8: {}", e)),
        RespValue::SimpleString(s) => Ok(s.clone()),
        _ => Err(anyhow!("Expected bulk string or simple string")),
    }
}

/// Extracts raw bytes from a bulk or simple string RESP value.
pub fn extract_bulk_bytes(value: &RespValue) -> Result<Vec<u8>> {
    match value {
        RespValue::BulkString(Some(bytes)) => Ok(bytes.clone()),
        RespValue::SimpleString(s) => Ok(s.as_bytes().to_vec()),
        _ => Err(anyhow!("Expected bulk string or simple string")),
    }
}

/// Extracts a 64-bit signed integer from an integer or string RESP value.
pub fn extract_integer(value: &RespValue) -> Result<i64> {
    match value {
        RespValue::Integer(i) => Ok(*i),
        RespValue::BulkString(Some(bytes)) => std::str::from_utf8(bytes)?
            .parse::<i64>()
            .map_err(|_| anyhow!("ERR value is not an integer or out of range")),
        RespValue::SimpleString(s) => s
            .parse::<i64>()
            .map_err(|_| anyhow!("ERR value is not an integer or out of range")),
        _ => Err(anyhow!("ERR value is not an integer or out of range")),
    }
}

/// Extracts a finite or infinite `f64` from an integer or string RESP value, rejecting `NaN`.
pub fn extract_float(value: &RespValue) -> Result<f64> {
    match value {
        RespValue::Integer(i) => Ok(*i as f64),
        RespValue::BulkString(Some(bytes)) => {
            let s = std::str::from_utf8(bytes)?;
            parse_float_str(s)
        }
        RespValue::SimpleString(s) => parse_float_str(s),
        _ => Err(anyhow!("ERR value is not a valid float")),
    }
}

fn parse_float_str(s: &str) -> Result<f64> {
    let val = s
        .parse::<f64>()
        .map_err(|_| anyhow!("ERR value is not a valid float"))?;
    if val.is_nan() {
        return Err(anyhow!("ERR value is not a valid float"));
    }

    Ok(val)
}

/// Verifies that `args` has exactly `expected` elements for `cmd`.
pub fn check_arity(args: &[RespValue], expected: usize, cmd: &str) -> Result<()> {
    if args.len() != expected {
        return Err(anyhow!(
            "ERR wrong number of arguments for '{}' command",
            cmd
        ));
    }
    Ok(())
}

/// Verifies that `args` has at least `min` elements for `cmd`.
pub fn check_min_arity(args: &[RespValue], min: usize, cmd: &str) -> Result<()> {
    if args.len() < min {
        return Err(anyhow!(
            "ERR wrong number of arguments for '{}' command",
            cmd
        ));
    }
    Ok(())
}

/// Parses a single-key command (`CMD key`).
pub fn parse_key_only(
    args: &[RespValue],
    cmd: &str,
    build: fn(String) -> Command,
) -> Result<Command> {
    check_arity(args, 1, cmd)?;
    Ok(build(extract_bulk_string(&args[0])?))
}

/// Parses a two-argument command taking a key and raw byte payload (`CMD key value`).
pub fn parse_key_and_bytes(
    args: &[RespValue],
    cmd: &str,
    build: fn(String, Vec<u8>) -> Command,
) -> Result<Command> {
    check_arity(args, 2, cmd)?;
    let key = extract_bulk_string(&args[0])?;
    let bytes = extract_bulk_bytes(&args[1])?;
    Ok(build(key, bytes))
}

/// Parses a variadic command taking a key followed by one or more byte payloads (`CMD key arg ...`).
pub fn parse_key_and_many_bytes(
    args: &[RespValue],
    cmd: &str,
    build: fn(String, Vec<Vec<u8>>) -> Command,
) -> Result<Command> {
    check_min_arity(args, 2, cmd)?;
    let key = extract_bulk_string(&args[0])?;
    let items: Result<Vec<Vec<u8>>> = args[1..].iter().map(extract_bulk_bytes).collect();
    Ok(build(key, items?))
}

/// Parses a range command taking a key and two integer bounds (`CMD key start stop`).
pub fn parse_key_and_range(
    args: &[RespValue],
    cmd: &str,
    build: fn(String, i64, i64) -> Command,
) -> Result<Command> {
    check_arity(args, 3, cmd)?;
    let key = extract_bulk_string(&args[0])?;
    let start = extract_integer(&args[1])?;
    let stop = extract_integer(&args[2])?;
    Ok(build(key, start, stop))
}
