use super::zset_ops::ZSet;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

/// Error returned when a command targets a key holding an incompatible `DataType`.
pub const WRONGTYPE_ERR: &str = "WRONGTYPE Operation against a key holding the wrong kind of value";

/// Data variants stored under a key.
#[derive(Debug, Clone)]
pub enum DataType {
    String(Vec<u8>),
    List(VecDeque<Vec<u8>>),
    Set(HashSet<Vec<u8>>),
    Hash(HashMap<Vec<u8>, Vec<u8>>),
    ZSet(ZSet),
}

/// Value stored in the key map together with an optional expiration timestamp.
#[derive(Debug, Clone)]
pub struct StoredValue {
    pub data: DataType,
    pub expires_at: Option<Instant>,
}

impl StoredValue {
    /// Creates a value with no expiration.
    pub fn new(data: DataType) -> Self {
        Self {
            data,
            expires_at: None,
        }
    }

    /// Creates a value that expires after `ttl`, returning `Err` if `Instant` overflows.
    pub fn with_expiry(data: DataType, ttl: Duration) -> Result<Self, String> {
        Ok(Self {
            data,
            expires_at: Some(
                Instant::now()
                    .checked_add(ttl)
                    .ok_or("ERR Expiration time overflow")?,
            ),
        })
    }

    /// Returns `true` if this value has an expiration timestamp in the past.
    pub fn is_expired(&self) -> bool {
        self.expires_at
            .map(|exp| Instant::now() > exp)
            .unwrap_or(false)
    }

    /// Returns a slice of the string payload, or `WRONGTYPE_ERR`.
    pub fn expect_string(&self) -> Result<&[u8], String> {
        match &self.data {
            DataType::String(bytes) => Ok(bytes),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a reference to the list payload, or `WRONGTYPE_ERR`.
    pub fn expect_list(&self) -> Result<&VecDeque<Vec<u8>>, String> {
        match &self.data {
            DataType::List(list) => Ok(list),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a mutable reference to the list payload, or `WRONGTYPE_ERR`.
    pub fn expect_list_mut(&mut self) -> Result<&mut VecDeque<Vec<u8>>, String> {
        match &mut self.data {
            DataType::List(list) => Ok(list),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a reference to the set payload, or `WRONGTYPE_ERR`.
    pub fn expect_set(&self) -> Result<&HashSet<Vec<u8>>, String> {
        match &self.data {
            DataType::Set(set) => Ok(set),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a mutable reference to the set payload, or `WRONGTYPE_ERR`.
    pub fn expect_set_mut(&mut self) -> Result<&mut HashSet<Vec<u8>>, String> {
        match &mut self.data {
            DataType::Set(set) => Ok(set),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a reference to the hash payload, or `WRONGTYPE_ERR`.
    pub fn expect_hash(&self) -> Result<&HashMap<Vec<u8>, Vec<u8>>, String> {
        match &self.data {
            DataType::Hash(hash) => Ok(hash),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a mutable reference to the hash payload, or `WRONGTYPE_ERR`.
    pub fn expect_hash_mut(&mut self) -> Result<&mut HashMap<Vec<u8>, Vec<u8>>, String> {
        match &mut self.data {
            DataType::Hash(hash) => Ok(hash),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a reference to the sorted set payload, or `WRONGTYPE_ERR`.
    pub fn expect_zset(&self) -> Result<&ZSet, String> {
        match &self.data {
            DataType::ZSet(set) => Ok(set),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }

    /// Returns a mutable reference to the sorted set payload, or `WRONGTYPE_ERR`.
    pub fn expect_zset_mut(&mut self) -> Result<&mut ZSet, String> {
        match &mut self.data {
            DataType::ZSet(set) => Ok(set),
            _ => Err(WRONGTYPE_ERR.to_string()),
        }
    }
}
