//! Native Unix values stay readable UTF-8 strings where possible. Otherwise JSON
//! carries an object `{"unix_bytes":[0,255,...]}` containing the exact OS bytes.
//! This encoding is for native paths/argv, not declared pack-relative UTF-8 names.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Wire {
    Text(String),
    Bytes(UnixBytes),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UnixBytes {
    unix_bytes: Vec<u8>,
}

fn decode(wire: Wire) -> OsString {
    match wire {
        Wire::Text(text) => text.into(),
        Wire::Bytes(bytes) => OsString::from_vec(bytes.unix_bytes),
    }
}

pub fn value(native: &OsStr) -> serde_json::Value {
    match native.to_str() {
        Some(text) => serde_json::Value::String(text.to_owned()),
        None => serde_json::json!({"unix_bytes": native.as_bytes()}),
    }
}

struct Native<'a>(&'a OsStr);
impl Serialize for Native<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0.to_str() {
            Some(text) => serializer.serialize_str(text),
            None => {
                use serde::ser::SerializeStruct;
                let mut object = serializer.serialize_struct("UnixBytes", 1)?;
                object.serialize_field("unix_bytes", self.0.as_bytes())?;
                object.end()
            }
        }
    }
}

pub mod path {
    use super::*;
    pub fn serialize<S: Serializer>(
        value: &std::path::Path,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        Native(value.as_os_str()).serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<PathBuf, D::Error> {
        Wire::deserialize(deserializer).map(|wire| PathBuf::from(decode(wire)))
    }
}

pub mod paths {
    use super::*;
    pub fn serialize<S: Serializer>(values: &[PathBuf], serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut sequence = serializer.serialize_seq(Some(values.len()))?;
        for value in values {
            sequence.serialize_element(&Native(value.as_os_str()))?;
        }
        sequence.end()
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<PathBuf>, D::Error> {
        Vec::<Wire>::deserialize(deserializer).map(|values| {
            values
                .into_iter()
                .map(|wire| PathBuf::from(decode(wire)))
                .collect()
        })
    }
}

pub mod argv {
    use super::*;
    pub fn serialize<S: Serializer>(values: &[OsString], serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut sequence = serializer.serialize_seq(Some(values.len()))?;
        for value in values {
            sequence.serialize_element(&Native(value))?;
        }
        sequence.end()
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<OsString>, D::Error> {
        Vec::<Wire>::deserialize(deserializer)
            .map(|values| values.into_iter().map(decode).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Serialize, Deserialize)]
    struct Boundary {
        #[serde(with = "path")]
        path: PathBuf,
        #[serde(with = "argv")]
        argv: Vec<OsString>,
    }
    #[test]
    fn native_paths_and_arguments_roundtrip() -> Result<(), serde_json::Error> {
        let opaque = OsString::from_vec(b"/tmp/opaque-\xff/file".to_vec());
        let boundary = Boundary {
            path: opaque.clone().into(),
            argv: vec!["readable".into(), opaque.clone()],
        };
        let json = serde_json::to_value(&boundary)?;
        assert_eq!(json["argv"][0], "readable");
        assert_eq!(json["argv"][1], value(&opaque));
        let restored: Boundary = serde_json::from_value(json)?;
        assert_eq!(restored.path, boundary.path);
        assert_eq!(restored.argv, boundary.argv);
        Ok(())
    }
}
