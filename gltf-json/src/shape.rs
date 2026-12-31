//! Shapes and node bounding volumes, which glTF 2.1 adds.
//!
//! A shape is a geometric primitive named once at the top level and referred
//! to by index. glTF 2.1 defines seven — box, capsule, convex mesh, cylinder,
//! mesh, plane and sphere — and leaves the door open for more: `shape.type`
//! is any string, so an unrecognized one is well-formed, not malformed.
//!
//! A node's `boundingVolume` names a shape and, optionally, a transform of
//! its own. Only a box and a sphere may serve as a bounding volume; the
//! others exist for physics and collision, which this crate only carries.

use crate::{extensions, mesh, Extras, Index};
use gltf_derive::Validate;
use serde_derive::{Deserialize, Serialize};

/// A geometric primitive.
#[derive(Clone, Debug, Deserialize, Serialize, Validate)]
pub struct Shape {
    /// The shape, when it is a box.
    #[serde(rename = "box")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub box_: Option<BoxShape>,

    /// The shape, when it is a capsule.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capsule: Option<Capsule>,

    /// The shape, when it is a convex hull of a mesh.
    #[serde(rename = "convexMesh")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub convex_mesh: Option<Mesh>,

    /// The shape, when it is a cylinder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cylinder: Option<Capsule>,

    /// The shape, when it is a mesh.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<Mesh>,

    /// The shape, when it is a plane.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plane: Option<Plane>,

    /// The shape, when it is a sphere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sphere: Option<Sphere>,

    /// Which of the above the shape is.
    ///
    /// A `String` and not an enum: glTF 2.1 allows a custom shape type, so an
    /// unrecognized one is well-formed and an extension may define it.
    #[serde(rename = "type")]
    pub type_: String,

    /// Extension specific data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<extensions::shape::Shape>,

    /// Optional application specific data.
    #[serde(default)]
    #[cfg_attr(feature = "extras", serde(skip_serializing_if = "Option::is_none"))]
    #[cfg_attr(not(feature = "extras"), serde(skip_serializing))]
    pub extras: Extras,

    /// An optional name for this shape.
    #[cfg(feature = "names")]
    #[cfg_attr(feature = "names", serde(skip_serializing_if = "Option::is_none"))]
    pub name: Option<String>,
}

/// A box, centred on the origin and aligned with the axes.
///
/// Named `BoxShape` rather than `Box`, which would shadow `std::boxed::Box`
/// wherever this module is glob-imported.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Validate)]
pub struct BoxShape {
    /// The lengths of its sides along X, Y and Z.
    #[serde(default = "unit_size")]
    pub size: [f32; 3],
}

/// A capsule or a cylinder along the Y axis, centred on the origin.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Validate)]
pub struct Capsule {
    /// The distance between the centres of the two ends.
    #[serde(default = "half")]
    pub height: f32,

    /// The radius at the -Y end.
    #[serde(rename = "radiusBottom")]
    #[serde(default = "quarter")]
    pub radius_bottom: f32,

    /// The radius at the +Y end.
    #[serde(rename = "radiusTop")]
    #[serde(default = "quarter")]
    pub radius_top: f32,
}

/// A plane through the origin, facing +Y, unbounded in X and Z.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Validate)]
pub struct Plane {}

/// A sphere centred on the origin.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Validate)]
pub struct Sphere {
    /// Its radius.
    #[serde(default = "half")]
    pub radius: f32,
}

/// A shape taken from a mesh's geometry.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Validate)]
pub struct Mesh {
    /// The mesh.
    pub mesh: Index<mesh::Mesh>,

    /// The skin, when the geometry is skinned.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin: Option<Index<crate::skin::Skin>>,
}

/// A volume that encloses a node and everything under it.
///
/// A renderer may cull against it without touching the geometry, and may
/// trust it: the specification requires it to contain the subtree.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, Validate)]
pub struct BoundingVolume {
    /// The shape of the volume. Only a box or a sphere may be one.
    pub shape: Index<Shape>,

    /// The volume's rotation, as a unit quaternion in the order x, y, z, w.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<[f32; 4]>,

    /// The volume's scale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f32; 3]>,

    /// The volume's translation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation: Option<[f32; 3]>,

    /// Extension specific data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<extensions::shape::BoundingVolume>,

    /// Optional application specific data.
    #[serde(default)]
    #[cfg_attr(feature = "extras", serde(skip_serializing_if = "Option::is_none"))]
    #[cfg_attr(not(feature = "extras"), serde(skip_serializing))]
    pub extras: Extras,
}

fn unit_size() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

fn half() -> f32 {
    0.5
}

fn quarter() -> f32 {
    0.25
}

/// The seven shape types glTF 2.1 defines.
pub mod kind {
    /// A box.
    pub const BOX: &str = "box";
    /// A capsule.
    pub const CAPSULE: &str = "capsule";
    /// The convex hull of a mesh.
    pub const CONVEX_MESH: &str = "convexMesh";
    /// A cylinder.
    pub const CYLINDER: &str = "cylinder";
    /// A mesh.
    pub const MESH: &str = "mesh";
    /// A plane.
    pub const PLANE: &str = "plane";
    /// A sphere.
    pub const SPHERE: &str = "sphere";
}
