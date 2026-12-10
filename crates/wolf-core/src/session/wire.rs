//! The session protocol's wire: length-prefixed msgpack frames, and the conversion of a serde
//! value to and from the [`rmpv::Value`] a frame holds (`specs/sessions.md#the-connection`).
//!
//! A typed body goes through `serde_json`'s value tree: [`to_value`] serializes it to a
//! [`serde_json::Value`] and converts that to msgpack, and [`from_value`] goes back. A map's keys
//! are then strings, an integer key its decimal string, and a float that is not finite is nil.

use std::collections::HashMap;
use std::hash::Hash;
use std::io::{self, Read, Write};
use std::sync::Arc;

use rmpv::Value;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::session::SessionError;

/// The largest frame body [`read_frame`] reads and [`write_frame`] writes, in bytes.
pub const MAX_FRAME: u32 = 256 * 1024 * 1024;

/// The bytes of the length prefix.
const PREFIX_LEN: usize = 4;

/// Writes `value` as one frame: its msgpack length as a 4-byte big-endian unsigned integer, then
/// the msgpack, in one write.
///
/// # Errors
///
/// [`io::ErrorKind::InvalidData`] for a body over [`MAX_FRAME`], and any error of the write.
pub fn write_frame<W: Write>(writer: &mut W, value: &Value) -> io::Result<()> {
    writer.write_all(&frame_bytes(value)?)
}

/// `value` as the bytes of one frame, as [`write_frame`] writes them.
pub(crate) fn frame_bytes(value: &Value) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; PREFIX_LEN];
    rmpv::encode::write_value(&mut bytes, value)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let len = u32::try_from(bytes.len() - PREFIX_LEN)
        .ok()
        .filter(|len| *len <= MAX_FRAME)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("a frame of {} bytes is over MAX_FRAME", bytes.len()),
            )
        })?;
    bytes[..PREFIX_LEN].copy_from_slice(&len.to_be_bytes());
    Ok(bytes)
}

/// Reads one frame and returns the msgpack value it holds.
///
/// The length is checked against [`MAX_FRAME`] before any of the body is read or allocated.
///
/// # Errors
///
/// [`io::ErrorKind::InvalidData`] for a length over [`MAX_FRAME`] or a body that is not one
/// msgpack value, [`io::ErrorKind::UnexpectedEof`] for a frame cut short, and any error of the
/// read.
pub fn read_frame<R: Read>(reader: &mut R) -> io::Result<Value> {
    let mut prefix = [0; PREFIX_LEN];
    reader.read_exact(&mut prefix)?;
    let len = u32::from_be_bytes(prefix);
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a frame length of {len} is over MAX_FRAME"),
        ));
    }
    let mut body = vec![0; len as usize];
    reader.read_exact(&mut body)?;
    rmpv::decode::read_value(&mut body.as_slice())
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// `value` as msgpack, through `serde_json`'s value tree.
///
/// # Errors
///
/// [`SessionError::Protocol`] when `value` does not serialize.
pub fn to_value<T: Serialize + ?Sized>(value: &T) -> Result<Value, SessionError> {
    let json = serde_json::to_value(value).map_err(|e| SessionError::Protocol(e.to_string()))?;
    Ok(json_to_msgpack(json))
}

/// The `T` msgpack `value` holds, through `serde_json`'s value tree.
///
/// # Errors
///
/// [`SessionError::Protocol`] when `value` holds a binary, an ext value or a string that is not
/// UTF-8, or does not deserialize as a `T`.
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, SessionError> {
    let json = msgpack_to_json(value)?;
    serde_json::from_value(json).map_err(|e| SessionError::Protocol(e.to_string()))
}

/// Converts a `serde_json` value to msgpack.
fn json_to_msgpack(json: serde_json::Value) -> Value {
    match json {
        serde_json::Value::Null => Value::Nil,
        serde_json::Value::Bool(b) => Value::Boolean(b),
        serde_json::Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                Value::from(u)
            } else if let Some(i) = n.as_i64() {
                Value::from(i)
            } else {
                n.as_f64().map_or(Value::Nil, Value::F64)
            }
        }
        serde_json::Value::String(s) => Value::String(s.into()),
        serde_json::Value::Array(items) => {
            Value::Array(items.into_iter().map(json_to_msgpack).collect())
        }
        serde_json::Value::Object(map) => Value::Map(
            map.into_iter()
                .map(|(k, v)| (Value::String(k.into()), json_to_msgpack(v)))
                .collect(),
        ),
    }
}

/// Converts msgpack to a `serde_json` value; an integer map key becomes its decimal string.
fn msgpack_to_json(value: Value) -> Result<serde_json::Value, SessionError> {
    Ok(match value {
        Value::Nil => serde_json::Value::Null,
        Value::Boolean(b) => serde_json::Value::Bool(b),
        Value::Integer(i) => match (i.as_u64(), i.as_i64()) {
            (Some(u), _) => serde_json::Value::from(u),
            (None, Some(i)) => serde_json::Value::from(i),
            (None, None) => return Err(protocol("an integer out of range")),
        },
        Value::F32(f) => float(f64::from(f)),
        Value::F64(f) => float(f),
        Value::String(s) => match s.into_str() {
            Some(s) => serde_json::Value::String(s),
            None => return Err(protocol("a string that is not UTF-8")),
        },
        Value::Array(items) => serde_json::Value::Array(
            items
                .into_iter()
                .map(msgpack_to_json)
                .collect::<Result<_, _>>()?,
        ),
        Value::Map(entries) => {
            let mut map = serde_json::Map::new();
            for (key, value) in entries {
                let key = match key {
                    Value::String(s) => s
                        .into_str()
                        .ok_or_else(|| protocol("a map key that is not UTF-8"))?,
                    Value::Integer(i) => i.to_string(),
                    _ => {
                        return Err(protocol(
                            "a map key that is neither a string nor an integer",
                        ))
                    }
                };
                map.insert(key, msgpack_to_json(value)?);
            }
            serde_json::Value::Object(map)
        }
        Value::Binary(_) => return Err(protocol("a binary in a typed body")),
        Value::Ext(..) => return Err(protocol("an ext value in a typed body")),
    })
}

/// `f` as a JSON number, nil when it is not finite.
fn float(f: f64) -> serde_json::Value {
    serde_json::Number::from_f64(f).map_or(serde_json::Value::Null, serde_json::Value::Number)
}

/// A [`SessionError::Protocol`] of `what`.
fn protocol(what: &str) -> SessionError {
    SessionError::Protocol(what.to_owned())
}

/// Serde for an `Arc<T>` field, as `T`, since serde's `rc` feature is off.
pub(crate) mod arc {
    use super::{Arc, Deserialize, Deserializer, Serialize, Serializer};

    /// Serializes `value` as the `T` it holds.
    pub(crate) fn serialize<T: Serialize, S: Serializer>(
        value: &Arc<T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        T::serialize(value, serializer)
    }

    /// Deserializes a `T` into a fresh `Arc`.
    pub(crate) fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<T>, D::Error> {
        T::deserialize(deserializer).map(Arc::new)
    }
}

/// Serde for an `Arc<str>` field, as a string.
pub(crate) mod arc_str {
    use super::{Arc, Deserialize, Deserializer, Serializer};

    /// Serializes `value` as a string.
    pub(crate) fn serialize<S: Serializer>(
        value: &Arc<str>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(value)
    }

    /// Deserializes a string into a fresh `Arc<str>`.
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Arc<str>, D::Error> {
        String::deserialize(deserializer).map(Arc::from)
    }
}

/// Serde for a map of `Arc<V>` values, as a map of `V`.
pub(crate) mod arc_values {
    use super::{Arc, Deserialize, Deserializer, Hash, HashMap, Serialize, Serializer};

    /// Serializes `map` with each value as the `V` it holds.
    pub(crate) fn serialize<K: Serialize, V: Serialize, S: Serializer>(
        map: &HashMap<K, Arc<V>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(map.iter().map(|(k, v)| (k, &**v)))
    }

    /// Deserializes a map of `V`, each value into a fresh `Arc`.
    pub(crate) fn deserialize<'de, K, V, D>(deserializer: D) -> Result<HashMap<K, Arc<V>>, D::Error>
    where
        K: Deserialize<'de> + Eq + Hash,
        V: Deserialize<'de>,
        D: Deserializer<'de>,
    {
        let map = HashMap::<K, V>::deserialize(deserializer)?;
        Ok(map.into_iter().map(|(k, v)| (k, Arc::new(v))).collect())
    }
}

/// Serde for [`wolf_vt::Underline`], which `wolf-vt` derives none for.
#[derive(Serialize, Deserialize)]
#[serde(remote = "wolf_vt::Underline")]
pub(crate) enum UnderlineDef {
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

/// Serde for [`wolf_vt::CellWidth`], which `wolf-vt` derives none for.
#[derive(Serialize, Deserialize)]
#[serde(remote = "wolf_vt::CellWidth")]
pub(crate) enum CellWidthDef {
    Narrow,
    Wide,
    SpacerTail,
    SpacerHead,
}

/// Serde for [`wolf_vt::CursorStyle`], which `wolf-vt` derives none for.
#[derive(Serialize, Deserialize)]
#[serde(remote = "wolf_vt::CursorStyle")]
pub(crate) enum CursorStyleDef {
    Block,
    Bar,
    Underline,
    BlockHollow,
}
