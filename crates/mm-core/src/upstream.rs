//! Which Upstream record a Corpus record came from, and the hash that tells when it changes
//! (ADR-0031). The hashes are computed by `mm-import`; here they are only carried and
//! compared.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The Upstream record a record was imported from: its `Name|SOURCE` key in the Corpus and
/// the [`ContentHash`] of its canonical form when it was imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpstreamRecord {
    pub key: UpstreamKey,
    pub hash: ContentHash,
}

/// An Upstream record's key exactly as 5e.tools writes it, case included: `|`-separated
/// parts, the name first and the source last, e.g. `Great Weapon Master|XPHB`. A subclass's
/// or feature's key has more parts, naming its class (research 08 §5.2).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UpstreamKey(Box<str>);

/// Why a string is not an [`UpstreamKey`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not an upstream key (`Name|SOURCE`, no part empty)")]
pub struct UpstreamKeyError(pub String);

impl UpstreamKey {
    /// Parses two or more `|`-separated parts, none empty.
    ///
    /// # Errors
    /// If `text` is not of that form.
    pub fn parse(text: &str) -> Result<UpstreamKey, UpstreamKeyError> {
        if text.contains('|') && text.split('|').all(|part| !part.is_empty()) {
            Ok(UpstreamKey(text.into()))
        } else {
            Err(UpstreamKeyError(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for UpstreamKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for UpstreamKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", &*self.0)
    }
}

impl Serialize for UpstreamKey {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for UpstreamKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        UpstreamKey::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A sha256 digest, written as 64 lowercase hex digits: an Upstream record's hash, or the
/// hash an Encoding was reviewed against.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ContentHash([u8; 32]);

/// Why a string is not a [`ContentHash`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a sha256 hash (64 lowercase hex digits)")]
pub struct ContentHashError(pub String);

impl ContentHash {
    /// The digest these 32 bytes are.
    pub fn from_bytes(bytes: [u8; 32]) -> ContentHash {
        ContentHash(bytes)
    }

    /// Parses 64 lowercase hex digits.
    ///
    /// # Errors
    /// If `text` is not of that form.
    pub fn parse(text: &str) -> Result<ContentHash, ContentHashError> {
        let fail = || ContentHashError(text.to_owned());
        let digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        if text.len() != 64 {
            return Err(fail());
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
            let (high, low) = digit(pair[0]).zip(digit(pair[1])).ok_or_else(fail)?;
            *byte = high << 4 | low;
        }
        Ok(ContentHash(bytes))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ContentHash({self})")
    }
}

impl Serialize for ContentHash {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for ContentHash {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        ContentHash::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_two_or_more_nonempty_parts() {
        for text in ["Test Relic|TST", "Test Path|Test Warrior|TST|TST"] {
            assert_eq!(
                UpstreamKey::parse(text).map(|k| k.to_string()),
                Ok(text.to_owned())
            );
        }
        for text in ["", "Test Relic", "|TST", "Test Relic|", "Test||TST"] {
            assert!(UpstreamKey::parse(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn a_hash_reads_and_writes_as_lowercase_hex() {
        let text = "00ff10a0000000000000000000000000000000000000000000000000000000ab";
        let hash = ContentHash::parse(text).expect("a hash");
        assert_eq!(hash.as_bytes()[..4], [0x00, 0xff, 0x10, 0xa0]);
        assert_eq!(hash.as_bytes()[31], 0xab);
        assert_eq!(hash.to_string(), text);
    }

    #[test]
    fn anything_but_64_lowercase_hex_digits_is_refused() {
        for text in [
            "",
            "abc",
            &"A".repeat(64),
            &"g".repeat(64),
            &"0".repeat(63),
            &"0".repeat(65),
        ] {
            assert!(ContentHash::parse(text).is_err(), "{text:?}");
        }
    }
}
