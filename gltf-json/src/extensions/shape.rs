use gltf_derive::Validate;
use serde_derive::{Deserialize, Serialize};

/// A shape.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Validate)]
pub struct Shape {}

/// A node's bounding volume.
#[derive(Clone, Debug, Default, Deserialize, Serialize, Validate)]
pub struct BoundingVolume {}
