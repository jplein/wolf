//! The IDs of a session, a window and a tab, [`SessionId`] (`specs/wolf-command.md`), [`WindowId`]
//! (`specs/application-state.md#2-the-state-model`) and [`TabId`]
//! (`specs/cli-and-file-open.md#3-tab-ids`): each a random version-4 UUID. The window state saves
//! the last two, and a terminal carries the ID of its session in [`WOLF_SESSION_ID_ENV`].

use std::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The variable a terminal session finds its session's ID in. The `wolf` command reads it to
/// send a file to that session's server, to route a request to the tab showing the session, and
/// to take an absent `--session` from, on a command that requires one.
pub const WOLF_SESSION_ID_ENV: &str = "WOLF_SESSION_ID";

/// The positions of the hyphens in the `8-4-4-4-12` form.
const HYPHENS: [usize; 4] = [8, 13, 18, 23];

/// The length of the `8-4-4-4-12` form.
const TEXT_LEN: usize = 36;

/// The bits of a fresh random version-4 UUID.
fn random_bits() -> u128 {
    let mut bytes = [0u8; 16];
    // SAFETY: `bytes` is valid for its 16 bytes, under getentropy's 256-byte limit.
    let rc = unsafe { libc::getentropy(bytes.as_mut_ptr().cast(), bytes.len()) };
    assert!(
        rc == 0,
        "getentropy failed: {}",
        std::io::Error::last_os_error()
    );
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    u128::from_be_bytes(bytes)
}

/// The bits `text` writes in the `8-4-4-4-12` form, hex digits in either case.
fn parse_bits(text: &str) -> Option<u128> {
    let bytes = text.as_bytes();
    if bytes.len() != TEXT_LEN {
        return None;
    }
    let mut value: u128 = 0;
    for (i, &byte) in bytes.iter().enumerate() {
        if HYPHENS.contains(&i) {
            if byte != b'-' {
                return None;
            }
            continue;
        }
        let digit = char::from(byte).to_digit(16)?;
        value = (value << 4) | u128::from(digit);
    }
    Some(value)
}

/// Writes `bits` in the lowercase `8-4-4-4-12` form.
fn fmt_bits(bits: u128, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let hex = format!("{bits:032x}");
    write!(
        f,
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// Defines a UUID ID type over the functions above.
macro_rules! uuid_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub struct $name(u128);

        impl $name {
            /// A fresh random version-4 UUID.
            ///
            /// # Panics
            ///
            /// When the operating system's entropy source fails, which leaves no way to make an
            /// ID.
            #[must_use]
            pub fn random() -> $name {
                $name(random_bits())
            }

            /// The ID `text` writes in the `8-4-4-4-12` form, hex digits in either case; `None`
            /// for anything else, braces and surrounding whitespace included. Any version parses.
            #[must_use]
            pub fn parse(text: &str) -> Option<$name> {
                parse_bits(text).map($name)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt_bits(self.0, f)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<$name, D::Error> {
                struct IdVisitor;

                impl Visitor<'_> for IdVisitor {
                    type Value = $name;

                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        f.write_str("a UUID string in the 8-4-4-4-12 form")
                    }

                    fn visit_str<E: de::Error>(self, text: &str) -> Result<$name, E> {
                        $name::parse(text)
                            .ok_or_else(|| E::invalid_value(de::Unexpected::Str(text), &self))
                    }
                }

                deserializer.deserialize_str(IdVisitor)
            }
        }
    };
}

uuid_id! {
    /// A session's ID: a UUID, written as lowercase `8-4-4-4-12` hex and serialized as that string.
    SessionId
}

uuid_id! {
    /// A window's ID: a UUID, written as lowercase `8-4-4-4-12` hex and serialized as that string.
    WindowId
}

uuid_id! {
    /// A tab's ID: a UUID, written as lowercase `8-4-4-4-12` hex and serialized as that string.
    TabId
}
