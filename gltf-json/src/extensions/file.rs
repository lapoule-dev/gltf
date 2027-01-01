use gltf_derive::Validate;
use serde_derive::{Deserialize, Serialize};

/// A resource the asset refers to.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Validate)]
pub struct File {}

/// Another name a file answers to.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Validate)]
pub struct Alias {}

/// A glTF asset held in another file.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Validate)]
pub struct ExternalAsset {}

/// A unique identifier.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Validate)]
pub struct UniqueId {}
