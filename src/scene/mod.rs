#[cfg(feature = "extensions")]
use serde_json::{Map, Value};

use crate::math::*;
use crate::{Camera, Document, Mesh, Skin};

/// Iterators.
pub mod iter;

/// The transform for a `Node`.
#[derive(Clone, Debug)]
pub enum Transform {
    /// 4x4 transformation matrix in column-major order.
    Matrix {
        /// 4x4 matrix.
        matrix: [[f32; 4]; 4],
    },

    /// Decomposed TRS properties.
    Decomposed {
        /// `[x, y, z]` vector.
        translation: [f32; 3],

        /// `[x, y, z, w]` quaternion, where `w` is the scalar.
        rotation: [f32; 4],

        /// `[x, y, z]` vector.
        scale: [f32; 3],
    },
}

impl Transform {
    /// Returns the matrix representation of this transform.
    ///
    /// If the transform is `Decomposed`, then the matrix is generated with the
    /// equation `matrix = translation * rotation * scale`.
    pub fn matrix(self) -> [[f32; 4]; 4] {
        match self {
            Transform::Matrix { matrix } => matrix,
            Transform::Decomposed {
                translation: t,
                rotation: r,
                scale: s,
            } => {
                let t = Matrix4::from_translation(Vector3::new(t[0], t[1], t[2]));
                let r = Matrix4::from_quaternion(Quaternion::new(r[3], r[0], r[1], r[2]));
                let s = Matrix4::from_nonuniform_scale(s[0], s[1], s[2]);
                (t * r * s).as_array()
            }
        }
    }

    /// Returns a decomposed representation of this transform.
    ///
    /// If the transform is `Matrix`, then the decomposition is extracted from the
    /// matrix.
    pub fn decomposed(self) -> ([f32; 3], [f32; 4], [f32; 3]) {
        match self {
            Transform::Matrix { matrix: m } => {
                let translation = [m[3][0], m[3][1], m[3][2]];
                #[rustfmt::skip]
                let mut i = Matrix3::new(
                    m[0][0], m[0][1], m[0][2],
                    m[1][0], m[1][1], m[1][2],
                    m[2][0], m[2][1], m[2][2],
                );
                let sx = i.x.magnitude();
                let sy = i.y.magnitude();
                let sz = i.determinant().signum() * i.z.magnitude();
                let scale = [sx, sy, sz];
                i.x.multiply(1.0 / sx);
                i.y.multiply(1.0 / sy);
                i.z.multiply(1.0 / sz);
                let r = Quaternion::from_matrix(i);
                let rotation = [r.v.x, r.v.y, r.v.z, r.s];
                (translation, rotation, scale)
            }
            Transform::Decomposed {
                translation,
                rotation,
                scale,
            } => (translation, rotation, scale),
        }
    }
}

/// The transform for a `Node`, in the precision of its JSON (f64).
///
/// glTF's numbers are JSON numbers. A node placed in an Earth-centred frame,
/// as 3D Tiles content is, carries translations of millions of metres, where
/// f32 values are half a metre apart: [`Transform`] holds them rounded, this
/// holds them as written.
#[derive(Clone, Debug)]
pub enum TransformF64 {
    /// 4x4 transformation matrix in column-major order.
    Matrix {
        /// 4x4 matrix.
        matrix: [[f64; 4]; 4],
    },

    /// Decomposed TRS properties.
    Decomposed {
        /// `[x, y, z]` vector.
        translation: [f64; 3],

        /// `[x, y, z, w]` quaternion, where `w` is the scalar.
        rotation: [f64; 4],

        /// `[x, y, z]` vector.
        scale: [f64; 3],
    },
}

impl TransformF64 {
    /// Returns the matrix representation of this transform, column-major.
    ///
    /// If the transform is `Decomposed`, then the matrix is generated with the
    /// equation `matrix = translation * rotation * scale`.
    pub fn matrix(self) -> [[f64; 4]; 4] {
        match self {
            TransformF64::Matrix { matrix } => matrix,
            TransformF64::Decomposed {
                translation: t,
                rotation: [x, y, z, w],
                scale: s,
            } => [
                [
                    s[0] * (1.0 - 2.0 * (y * y + z * z)),
                    s[0] * 2.0 * (x * y + w * z),
                    s[0] * 2.0 * (x * z - w * y),
                    0.0,
                ],
                [
                    s[1] * 2.0 * (x * y - w * z),
                    s[1] * (1.0 - 2.0 * (x * x + z * z)),
                    s[1] * 2.0 * (y * z + w * x),
                    0.0,
                ],
                [
                    s[2] * 2.0 * (x * z + w * y),
                    s[2] * 2.0 * (y * z - w * x),
                    s[2] * (1.0 - 2.0 * (x * x + y * y)),
                    0.0,
                ],
                [t[0], t[1], t[2], 1.0],
            ],
        }
    }
}

/// A node in the node hierarchy.
///
/// When a node contains a skin, all its meshes contain `JOINTS_0` and `WEIGHTS_0`
/// attributes.
#[derive(Clone, Debug)]
pub struct Node<'a> {
    /// The parent `Document` struct.
    document: &'a Document,

    /// The corresponding JSON index.
    index: usize,

    /// The corresponding JSON struct.
    json: &'a json::scene::Node,
}

/// The root nodes of a scene.
#[derive(Clone, Debug)]
pub struct Scene<'a> {
    /// The parent `Document` struct.
    #[allow(dead_code)]
    document: &'a Document,

    /// The corresponding JSON index.
    index: usize,

    /// The corresponding JSON struct.
    json: &'a json::scene::Scene,
}

impl<'a> Node<'a> {
    /// Constructs a `Node`.
    pub(crate) fn new(document: &'a Document, index: usize, json: &'a json::scene::Node) -> Self {
        Self {
            document,
            index,
            json,
        }
    }

    /// Returns the internal JSON index.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Returns the camera referenced by this node.
    pub fn camera(&self) -> Option<Camera<'a>> {
        self.json
            .camera
            .as_ref()
            .map(|index| self.document.cameras().nth(index.value()).unwrap())
    }

    /// Returns an `Iterator` that visits the node's children.
    pub fn children(&self) -> iter::Children<'a> {
        iter::Children {
            document: self.document,
            iter: self.json.children.as_ref().map_or([].iter(), |x| x.iter()),
        }
    }

    /// Returns extension data unknown to this crate version.
    #[cfg(feature = "extensions")]
    #[cfg_attr(docsrs, doc(cfg(feature = "extensions")))]
    pub fn extensions(&self) -> Option<&Map<String, Value>> {
        let ext = self.json.extensions.as_ref()?;
        Some(&ext.others)
    }

    /// Queries extension data unknown to this crate version.
    #[cfg(feature = "extensions")]
    #[cfg_attr(docsrs, doc(cfg(feature = "extensions")))]
    pub fn extension_value(&self, ext_name: &str) -> Option<&Value> {
        let ext = self.json.extensions.as_ref()?;
        ext.others.get(ext_name)
    }

    /// Optional application specific data.
    pub fn extras(&self) -> &'a json::Extras {
        &self.json.extras
    }

    /// Returns the light at this node as defined by the `KHR_lights_punctual` extension.
    #[cfg(feature = "KHR_lights_punctual")]
    #[cfg_attr(docsrs, doc(cfg(feature = "KHR_lights_punctual")))]
    pub fn light(&self) -> Option<crate::khr_lights_punctual::Light<'a>> {
        if let Some(extensions) = self.json.extensions.as_ref() {
            if let Some(khr_lights_punctual) = extensions.khr_lights_punctual.as_ref() {
                let mut lights = self.document.lights().unwrap();
                Some(lights.nth(khr_lights_punctual.light.value()).unwrap())
            } else {
                None
            }
        } else {
            None
        }
    }

    /// Returns the mesh referenced by this node.
    pub fn mesh(&self) -> Option<Mesh<'a>> {
        self.json
            .mesh
            .as_ref()
            .map(|index| self.document.meshes().nth(index.value()).unwrap())
    }

    /// Whether this node is drawn.
    ///
    /// New in glTF 2.1, where it is the promotion of `KHR_node_visibility`.
    /// This is the node's own flag; visibility is **inherited**, so a node is
    /// drawn only if this is true for it and for every ancestor. Use
    /// [`Node::is_visible_in_tree`] to ask the inherited question.
    ///
    /// An invisible node still takes part in everything that is not drawing:
    /// its transform still positions its children, its joints still skin, its
    /// animations still run. It may not be cut out of the tree.
    pub fn visible(&self) -> bool {
        self.json.visible
    }

    /// Whether this node is drawn, its ancestors included.
    ///
    /// Walks up from `scene` to find this node; returns `None` when the node
    /// is not in that scene at all, which is not the same answer as "not
    /// drawn". A node reached by two paths is visible if either path is.
    pub fn is_visible_in_tree(&self, scene: &Scene<'a>) -> Option<bool> {
        fn walk(node: &Node<'_>, target: usize, visible: bool) -> Option<bool> {
            let visible = visible && node.visible();
            if node.index() == target {
                return Some(visible);
            }
            // `max`, not the first hit: reached by two paths, the node is
            // drawn if either path leaves it drawn.
            node.children()
                .filter_map(|child| walk(&child, target, visible))
                .reduce(|a, b| a || b)
        }
        scene
            .nodes()
            .filter_map(|root| walk(&root, self.index(), true))
            .reduce(|a, b| a || b)
    }

    /// The volume that contains this node and everything under it.
    ///
    /// New in glTF 2.1. The specification requires the volume to contain the
    /// whole subtree, so a renderer may cull against it without reading any
    /// geometry. Returns `None` when the node declares none, when the shape
    /// it names is missing, or when that shape is not one a bounding volume
    /// may be -- only a box and a sphere may.
    pub fn bounding_volume(&self) -> Option<BoundingVolume> {
        let volume = self.json.bounding_volume.as_ref()?;
        let shape = self.document.shapes().nth(volume.shape.value())?;
        let rotation = volume.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let scale = volume.scale.unwrap_or([1.0, 1.0, 1.0]);
        let translation = volume.translation.unwrap_or([0.0, 0.0, 0.0]);
        match shape.type_.as_str() {
            json::shape::kind::BOX => {
                let size = shape.box_.as_ref()?.size;
                Some(BoundingVolume::Box {
                    half_extents: [
                        size[0] * 0.5 * scale[0],
                        size[1] * 0.5 * scale[1],
                        size[2] * 0.5 * scale[2],
                    ],
                    rotation,
                    translation,
                })
            }
            json::shape::kind::SPHERE => {
                // A sphere under a non-uniform scale is an ellipsoid, which
                // this is not. The largest axis is taken, so the volume still
                // contains the subtree: a bounding volume that is too small
                // culls away geometry that should have drawn.
                let radius = shape.sphere.as_ref()?.radius;
                let widest = scale[0].abs().max(scale[1].abs()).max(scale[2].abs());
                Some(BoundingVolume::Sphere {
                    radius: radius * widest,
                    translation,
                })
            }
            // A capsule, a cylinder, a mesh, a plane, or a type an extension
            // defined: carried by the file, but not a bounding volume.
            _ => None,
        }
    }

    /// The glTF asset held in another file that stands in for this node's
    /// contents.
    ///
    /// New in glTF 2.1. A node that has one may not also have a mesh.
    pub fn external_asset(&self) -> Option<&'a json::file::ExternalAsset> {
        let index = self.json.external_asset.as_ref()?;
        self.document.as_json().external_assets.get(index.value())
    }

    /// Optional user-defined name for this object.
    #[cfg(feature = "names")]
    pub fn name(&self) -> Option<&'a str> {
        self.json.name.as_deref()
    }

    /// Returns the node's transform, in f32.
    ///
    /// A node far from its frame's origin loses precision here: see
    /// [`Node::transform_f64`].
    pub fn transform(&self) -> Transform {
        match self.transform_f64() {
            TransformF64::Matrix { matrix } => Transform::Matrix {
                matrix: matrix.map(|c| c.map(|v| v as f32)),
            },
            TransformF64::Decomposed {
                translation,
                rotation,
                scale,
            } => Transform::Decomposed {
                translation: translation.map(|v| v as f32),
                rotation: rotation.map(|v| v as f32),
                scale: scale.map(|v| v as f32),
            },
        }
    }

    /// Returns the node's transform as its JSON writes it, in f64.
    pub fn transform_f64(&self) -> TransformF64 {
        if let Some(m) = self.json.matrix {
            TransformF64::Matrix {
                matrix: [
                    [m[0], m[1], m[2], m[3]],
                    [m[4], m[5], m[6], m[7]],
                    [m[8], m[9], m[10], m[11]],
                    [m[12], m[13], m[14], m[15]],
                ],
            }
        } else {
            TransformF64::Decomposed {
                translation: self.json.translation.unwrap_or([0.0, 0.0, 0.0]),
                rotation: self.json.rotation.unwrap_or_default().0,
                scale: self.json.scale.unwrap_or([1.0, 1.0, 1.0]),
            }
        }
    }

    /// Returns the skin referenced by this node.
    pub fn skin(&self) -> Option<Skin<'a>> {
        self.json
            .skin
            .as_ref()
            .map(|index| self.document.skins().nth(index.value()).unwrap())
    }

    /// Returns the weights of the instantiated morph target.
    pub fn weights(&self) -> Option<&'a [f32]> {
        self.json.weights.as_deref()
    }
}

impl<'a> Scene<'a> {
    /// Constructs a `Scene`.
    pub(crate) fn new(document: &'a Document, index: usize, json: &'a json::scene::Scene) -> Self {
        Self {
            document,
            index,
            json,
        }
    }

    /// Returns the internal JSON index.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Returns extension data unknown to this crate version.
    #[cfg(feature = "extensions")]
    #[cfg_attr(docsrs, doc(cfg(feature = "extensions")))]
    pub fn extensions(&self) -> Option<&Map<String, Value>> {
        let ext = self.json.extensions.as_ref()?;
        Some(&ext.others)
    }

    /// Queries extension data unknown to this crate version.
    #[cfg(feature = "extensions")]
    #[cfg_attr(docsrs, doc(cfg(feature = "extensions")))]
    pub fn extension_value(&self, ext_name: &str) -> Option<&Value> {
        let ext = self.json.extensions.as_ref()?;
        ext.others.get(ext_name)
    }

    /// Optional application specific data.
    pub fn extras(&self) -> &'a json::Extras {
        &self.json.extras
    }

    /// Optional user-defined name for this object.
    #[cfg(feature = "names")]
    pub fn name(&self) -> Option<&'a str> {
        self.json.name.as_deref()
    }

    /// Returns an `Iterator` that visits each root node of the scene.
    pub fn nodes(&self) -> iter::Nodes<'a> {
        iter::Nodes {
            document: self.document,
            iter: self.json.nodes.iter(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::math::*;
    use crate::scene::Transform;
    use std::f32::consts::PI;

    fn rotate(x: f32, y: f32, z: f32, r: f32) -> [f32; 4] {
        let r = Quaternion::from_axis_angle(Vector3::new(x, y, z).normalize(), r);
        [r.v.x, r.v.y, r.v.z, r.s]
    }

    fn test_decompose(translation: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) {
        let matrix = Transform::Decomposed {
            translation,
            rotation,
            scale,
        }
        .matrix();
        let (translation, rotation, scale) = Transform::Matrix { matrix }.decomposed();
        let check = Transform::Decomposed {
            translation,
            rotation,
            scale,
        }
        .matrix();
        assert_relative_eq!(
            Matrix4::from_array(check),
            Matrix4::from_array(matrix),
            epsilon = 0.05
        );
    }

    fn test_decompose_rotation(rotation: [f32; 4]) {
        let translation = [1.0, -2.0, 3.0];
        let scale = [1.0, 1.0, 1.0];
        test_decompose(translation, rotation, scale);
    }

    fn test_decompose_scale(scale: [f32; 3]) {
        let translation = [1.0, 2.0, 3.0];
        let rotation = rotate(1.0, 0.0, 0.0, PI / 2.0);
        test_decompose(translation, rotation, scale);
    }

    fn test_decompose_translation(translation: [f32; 3]) {
        let rotation = [0.0, 0.0, 0.0, 1.0];
        let scale = [1.0, 1.0, 1.0];
        test_decompose(translation, rotation, scale);
    }

    #[test]
    fn decompose_identity() {
        let translation = [0.0, 0.0, 0.0];
        let rotation = [0.0, 0.0, 0.0, 1.0];
        let scale = [1.0, 1.0, 1.0];
        test_decompose(translation, rotation, scale);
    }

    #[test]
    fn decompose_translation_unit_x() {
        let translation = [1.0, 0.0, 0.0];
        test_decompose_translation(translation);
    }

    #[test]
    fn decompose_translation_unit_y() {
        let translation = [0.0, 1.0, 0.0];
        test_decompose_translation(translation);
    }

    #[test]
    fn decompose_translation_unit_z() {
        let translation = [0.0, 0.0, 1.0];
        test_decompose_translation(translation);
    }

    #[test]
    fn decompose_translation_random0() {
        let translation = [1.0, -1.0, 1.0];
        test_decompose_translation(translation);
    }

    #[test]
    fn decompose_translation_random1() {
        let translation = [-1.0, -1.0, -1.0];
        test_decompose_translation(translation);
    }

    #[test]
    fn decompose_translation_random2() {
        let translation = [-10.0, 100000.0, -0.0001];
        test_decompose_translation(translation);
    }

    #[test]
    fn decompose_rotation_xaxis() {
        let rotation = rotate(1.0, 0.0, 0.0, PI / 2.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_yaxis() {
        let rotation = rotate(0.0, 1.0, 0.0, PI / 2.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_zaxis() {
        let rotation = rotate(0.0, 0.0, 1.0, PI / 2.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_negative_xaxis() {
        let rotation = rotate(-1.0, 0.0, 0.0, PI / 2.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_negative_yaxis() {
        let rotation = rotate(0.0, -1.0, 0.0, PI / 2.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_negative_zaxis() {
        let rotation = rotate(0.0, 0.0, -1.0, PI / 2.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_eighth_turn() {
        let rotation = rotate(1.0, 0.0, 0.0, PI / 4.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_negative_quarter_turn() {
        let rotation = rotate(0.0, 1.0, 0.0, -PI / 2.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_half_turn() {
        let rotation = rotate(0.0, 0.0, 1.0, PI);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_zero_turn_xaxis() {
        let rotation = rotate(1.0, 0.0, 0.0, 0.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_zero_turn_yaxis() {
        let rotation = rotate(0.0, 1.0, 0.0, 0.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_zero_turn_zaxis() {
        let rotation = rotate(0.0, 0.0, 1.0, 0.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_full_turn() {
        let rotation = rotate(1.0, 0.0, 0.0, 2.0 * PI);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_random0() {
        let rotation = rotate(1.0, 1.0, 1.0, PI / 3.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_rotation_random1() {
        let rotation = rotate(1.0, -1.0, 1.0, -PI / 6.0);
        test_decompose_rotation(rotation);
    }

    #[test]
    fn decompose_uniform_scale_up() {
        let scale = [100.0, 100.0, 100.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_uniform_scale_down() {
        let scale = [0.01, 0.01, 0.01];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_xscale_up() {
        let scale = [100.0, 1.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_xscale_down() {
        let scale = [0.001, 1.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_yscale_up() {
        let scale = [1.0, 100.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_yscale_down() {
        let scale = [1.0, 0.001, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_zscale_up() {
        let scale = [1.0, 1.0, 100.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_zscale_down() {
        let scale = [1.0, 1.0, 0.001];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_xscale_unit() {
        let scale = [-1.0, 1.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_xscale_up() {
        let scale = [-10.0, 1.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_xscale_down() {
        let scale = [-0.1, 1.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_yscale_unit() {
        let scale = [1.0, -1.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_yscale_up() {
        let scale = [1.0, -10.0, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_yscale_down() {
        let scale = [1.0, -0.1, 1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_zscale_unit() {
        let scale = [1.0, 1.0, -1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_zscale_up() {
        let scale = [1.0, 1.0, -10.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_negative_zscale_down() {
        let scale = [1.0, 1.0, -0.1];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_up_sml() {
        let scale = [10.0, 100.0, 1000.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_up_mls() {
        let scale = [100.0, 1000.0, 10.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_up_lsm() {
        let scale = [1000.0, 10.0, 100.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_down_sml() {
        let scale = [0.01, 0.001, 0.0001];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_down_mls() {
        let scale = [0.001, 0.0001, 0.01];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_down_lsm() {
        let scale = [0.0001, 0.01, 0.01];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_unit_ls() {
        let scale = [1.0, 100000.0, 0.000001];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_ms_negative_unit() {
        let scale = [10.0, 0.1, -1.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_ms_negative_up() {
        let scale = [10.0, 0.1, -10.0];
        test_decompose_scale(scale);
    }

    #[test]
    fn decompose_nonuniform_scale_ms_negative_down() {
        let scale = [10.0, 0.1, -0.1];
        test_decompose_scale(scale);
    }

    /// A node placed in an Earth-centred frame keeps its translation to the
    /// last bit of the f64 its JSON writes; the f32 transform keeps the
    /// values it always gave.
    #[test]
    fn a_node_far_from_its_origin_keeps_its_translation() {
        let (x, y, z) = (
            4_624_583.441_704_027_f64,
            4_376_484.187_169_384,
            -116_507.929_162_296,
        );
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0,1]}}],
            "nodes":[{{"matrix":[1,0,0,0,0,0,-1,0,0,1,0,0,{x},{y},{z},1]}},
                     {{"translation":[{x},{y},{z}]}}]}}"#
        );
        let gltf = crate::Gltf::from_slice(json.as_bytes()).expect("gltf");
        for node in gltf.nodes() {
            let m = node.transform_f64().matrix();
            assert_eq!(
                [m[3][0], m[3][1], m[3][2]],
                [x, y, z],
                "node {}",
                node.index()
            );
            let f = node.transform().matrix();
            assert_eq!([f[3][0], f[3][1], f[3][2]], [x as f32, y as f32, z as f32]);
            // What f32 holds there is decimetres away.
            assert!((f64::from(f[3][1]) - y).abs() > 0.1);
        }
    }
}

/// A volume that contains a node and everything under it.
///
/// Both forms are in the node's own space, with the bounding volume's
/// transform already applied; a consumer still applies the node's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BoundingVolume {
    /// A box, aligned with its own axes after `rotation`.
    Box {
        /// Half the length of each side, scaled.
        half_extents: [f32; 3],
        /// The box's rotation, as a unit quaternion in the order x, y, z, w.
        rotation: [f32; 4],
        /// The box's centre.
        translation: [f32; 3],
    },
    /// A sphere.
    Sphere {
        /// Its radius, scaled by the widest axis.
        radius: f32,
        /// Its centre.
        translation: [f32; 3],
    },
}
