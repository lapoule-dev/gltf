//! Files and external assets, which glTF 2.1 adds.
//!
//! A `file` names a resource by media type plus exactly one of a URI or a
//! buffer view, and an `externalAsset` points at one that is itself a glTF
//! asset. Together they let a node stand in for a whole asset held
//! elsewhere, so a scene can be assembled from pieces instead of one file.
//!
//! Nothing here resolves anything. These are the declarations as the JSON
//! holds them; following a reference is I/O, and I/O belongs to the consumer,
//! which alone knows what a URI means in its context and what it will spend.

use crate::{buffer, extensions, Extras, Index};
use gltf_derive::Validate;
use serde_derive::{Deserialize, Serialize};

/// A resource the asset refers to: a URI, or bytes inside the asset itself.
#[derive(Clone, Debug, Deserialize, Serialize, Validate)]
pub struct File {
    /// Other names this file answers to.
    ///
    /// A producer that renamed a file can keep its old name here, so a
    /// reference written against the old name still resolves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aliases: Option<Vec<Alias>>,

    /// The bytes, held in a buffer view of this asset.
    ///
    /// Exactly one of this and `uri` is defined.
    #[serde(rename = "bufferView")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buffer_view: Option<Index<buffer::View>>,

    /// The media type of the file, which is required: bytes carry no file
    /// name to guess from, and a URI's extension is a hint, not a promise.
    #[serde(rename = "mimeType")]
    pub mime_type: MimeType,

    /// Extension specific data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<extensions::file::File>,

    /// Optional application specific data.
    #[serde(default)]
    #[cfg_attr(feature = "extras", serde(skip_serializing_if = "Option::is_none"))]
    #[cfg_attr(not(feature = "extras"), serde(skip_serializing))]
    pub extras: Extras,

    /// An optional name for this file.
    #[cfg(feature = "names")]
    #[cfg_attr(feature = "names", serde(skip_serializing_if = "Option::is_none"))]
    pub name: Option<String>,

    /// Where the file is, relative to the asset.
    ///
    /// Exactly one of this and `bufferView` is defined.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
}

/// Another name a [`File`] answers to.
#[derive(Clone, Debug, Deserialize, Serialize, Validate)]
pub struct Alias {
    /// Extension specific data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<extensions::file::Alias>,

    /// Optional application specific data.
    #[serde(default)]
    #[cfg_attr(feature = "extras", serde(skip_serializing_if = "Option::is_none"))]
    #[cfg_attr(not(feature = "extras"), serde(skip_serializing))]
    pub extras: Extras,

    /// The alias.
    pub uri: String,
}

/// An IANA media type, as `file.mimeType` holds it.
///
/// glTF 2.1 allows a "Custom Media Type": any string. This is therefore a
/// `String` and not an enum — an unrecognized media type is well-formed, and
/// deciding what to do about it is the consumer's.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MimeType(pub String);

impl crate::validation::Validate for MimeType {}

/// A glTF asset held in another file.
#[derive(Clone, Debug, Deserialize, Serialize, Validate)]
pub struct ExternalAsset {
    /// Extension specific data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<extensions::file::ExternalAsset>,

    /// Optional application specific data.
    #[serde(default)]
    #[cfg_attr(feature = "extras", serde(skip_serializing_if = "Option::is_none"))]
    #[cfg_attr(not(feature = "extras"), serde(skip_serializing))]
    pub extras: Extras,

    /// The file holding the asset.
    pub file: Index<File>,

    /// An optional name for this external asset.
    #[cfg(feature = "names")]
    #[cfg_attr(feature = "names", serde(skip_serializing_if = "Option::is_none"))]
    pub name: Option<String>,
}

/// Which of the two mutually exclusive sources a [`File`] names.
///
/// The specification requires exactly one. A file that names both, or
/// neither, is malformed — and that is a distinction worth keeping in the
/// type, because "both" and "neither" fail differently for a consumer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSource {
    /// A URI, relative to the asset.
    Uri,
    /// A buffer view of this asset.
    BufferView,
}

impl File {
    /// Which source this file names, or `None` when it names both or neither.
    pub fn source(&self) -> Option<FileSource> {
        match (self.uri.is_some(), self.buffer_view.is_some()) {
            (true, false) => Some(FileSource::Uri),
            (false, true) => Some(FileSource::BufferView),
            _ => None,
        }
    }
}
