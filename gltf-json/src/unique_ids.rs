//! Unique identifiers, which glTF 2.1 adds.
//!
//! `uniqueIds` maps an identifier chosen by the producer to a JSON pointer
//! into the asset. It is how a thing in a glTF keeps a stable name across
//! edits, so a reference held elsewhere — an animation authored in another
//! file, a row in a database, an annotation — still finds it after the
//! indices have moved.
//!
//! The specification spells out which characters an identifier may not hold,
//! and forbids a pointer into `/uniqueIds` itself. Both are checked here:
//! the keys come from a file, and a consumer that uses one to build a path or
//! a filename deserves to be told it is not a name it can trust.

use crate::validation::{Error, Validate as _};
use crate::{extensions, Extras, Path, Root};
use gltf_derive::Validate;
use serde_derive::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The characters a unique identifier may not hold, besides the control ones.
///
/// They are the characters that mean something in a URI fragment, a JSON
/// pointer or a glob, and letting them through is how an identifier ends up
/// read as a path.
pub const FORBIDDEN: &[char] = &[
    ' ', '#', '*', ',', '.', ':', '|', '?', '@', '<', '>', '{', '}', '[', ']', '/', '\\', '%',
];

/// Whether `id` is a well-formed unique identifier.
///
/// Empty is not: a name that is nothing names nothing.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && !id.chars().any(|c| c.is_control() || FORBIDDEN.contains(&c))
}

/// Whether `pointer` is one a unique identifier may name.
///
/// A pointer into `/uniqueIds` would let an identifier name another
/// identifier, which the specification forbids — it is a cycle waiting to be
/// walked.
pub fn is_valid_pointer(pointer: &str) -> bool {
    pointer.starts_with('/') && !pointer.starts_with("/uniqueIds")
}

/// What one unique identifier points at.
#[derive(Clone, Debug, Deserialize, Serialize, Validate)]
pub struct UniqueId {
    /// A JSON pointer to the thing this identifier names.
    pub pointer: String,

    /// Extension specific data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<extensions::file::UniqueId>,

    /// Optional application specific data.
    #[serde(default)]
    #[cfg_attr(feature = "extras", serde(skip_serializing_if = "Option::is_none"))]
    #[cfg_attr(not(feature = "extras"), serde(skip_serializing))]
    pub extras: Extras,
}

impl UniqueId {
    /// Whether this entry's pointer is one an identifier may name.
    pub fn has_valid_pointer(&self) -> bool {
        is_valid_pointer(&self.pointer)
    }
}

/// The asset's unique identifiers, keyed by identifier.
///
/// A `BTreeMap` rather than a `HashMap`: the order is then the file's own
/// sorted order, so serializing twice gives the same bytes twice, which
/// matters to anything that compares or caches by digest.
///
/// A newtype rather than a bare alias, so validation has somewhere to live:
/// the keys come from a file, and both the character rule and the pointer
/// rule are checked rather than assumed.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(transparent)]
pub struct UniqueIds(pub BTreeMap<String, UniqueId>);

impl UniqueIds {
    /// The entries whose identifier or pointer the specification refuses.
    ///
    /// A consumer that is about to use an identifier as a key, a path or a
    /// filename should ask first.
    pub fn invalid(&self) -> impl Iterator<Item = (&String, &UniqueId)> {
        self.0
            .iter()
            .filter(|(id, entry)| !is_valid_id(id) || !entry.has_valid_pointer())
    }
}

impl std::ops::Deref for UniqueIds {
    type Target = BTreeMap<String, UniqueId>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl crate::validation::Validate for UniqueIds {
    fn validate<P, R>(&self, root: &Root, path: P, report: &mut R)
    where
        P: Fn() -> Path,
        R: FnMut(&dyn Fn() -> Path, Error),
    {
        for (id, entry) in &self.0 {
            let at = || path().key(id);
            if !is_valid_id(id) {
                report(&at, Error::Invalid);
            }
            if !entry.has_valid_pointer() {
                report(&|| at().field("pointer"), Error::Invalid);
            }
            entry.validate(root, at, report);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_identifier_may_not_hold_what_a_path_would_read() {
        assert!(is_valid_id("roof-left"));
        assert!(is_valid_id("tile_2026"));
        assert!(
            is_valid_id("café"),
            "non-ASCII is allowed, only the list is not"
        );

        assert!(!is_valid_id(""), "a name that is nothing names nothing");
        for bad in [
            "a b", "a#b", "a/b", "a\\b", "a%b", "a.b", "a[0]", "a:b", "a?b",
        ] {
            assert!(!is_valid_id(bad), "{bad} should be refused");
        }
        assert!(!is_valid_id("a\u{0}b"), "a control character is refused");
        assert!(!is_valid_id("a\nb"));
    }

    #[test]
    fn a_pointer_may_not_name_another_identifier() {
        assert!(is_valid_pointer("/nodes/0"));
        assert!(is_valid_pointer("/meshes/3/primitives/0"));

        assert!(!is_valid_pointer("/uniqueIds/other"));
        assert!(!is_valid_pointer("/uniqueIds"));
        assert!(!is_valid_pointer("nodes/0"), "a pointer starts at the root");
        assert!(!is_valid_pointer(""));
    }
}
