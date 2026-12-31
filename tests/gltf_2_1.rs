//! What glTF 2.1 adds, read back from JSON.
//!
//! These are about the parts a consumer gets wrong quietly: a default that is
//! `true` rather than zero, a version that gates on `minVersion` and not
//! `version`, a bounding volume that must never come out smaller than the
//! thing it bounds, and identifiers that come from a file.

use gltf::Gltf;

/// Reads `json` as a glTF asset, without the strict validator.
fn read(json: serde_json::Value) -> Gltf {
    let text = serde_json::to_vec(&json).expect("serialised");
    Gltf::from_slice_without_validation(&text).expect("read")
}

fn asset(min_version: Option<&str>) -> serde_json::Value {
    match min_version {
        Some(v) => serde_json::json!({ "version": "2.1", "minVersion": v }),
        None => serde_json::json!({ "version": "2.0" }),
    }
}

/// `node.visible` defaults to `true`, in the JSON and in `Node::default`.
///
/// A derived `Default` would make it `false`, and every producer in the
/// ecosystem builds nodes with `..Default::default()`. An asset written that
/// way would come out invisible, which is the one failure a renderer cannot
/// tell from a bug in itself.
#[test]
fn a_node_is_visible_unless_it_says_otherwise() {
    assert!(
        gltf::json::Node::default().visible,
        "a node built from Default is visible"
    );

    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "nodes": [{}, { "visible": false }, { "visible": true }],
    }));
    let visible: Vec<bool> = gltf.nodes().map(|n| n.visible()).collect();
    assert_eq!(visible, [true, false, true], "absent means visible");
}

/// Visibility is inherited, and a node reached by two paths is drawn if
/// either path leaves it drawn.
///
/// Taking the first path found would make the answer depend on the order the
/// children happen to be in.
#[test]
fn visibility_is_inherited_and_either_path_will_do() {
    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "scene": 0,
        "scenes": [{ "nodes": [0, 1] }],
        "nodes": [
            { "visible": false, "children": [2] },
            { "children": [2, 3] },
            {},
            { "visible": false, "children": [4] },
            {},
        ],
    }));
    let scene = gltf.scenes().next().expect("one scene");
    let visible = |i: usize| {
        gltf.nodes()
            .nth(i)
            .expect("node")
            .is_visible_in_tree(&scene)
    };

    assert_eq!(visible(0), Some(false), "an invisible root");
    assert_eq!(visible(1), Some(true));
    assert_eq!(
        visible(2),
        Some(true),
        "reached under both an invisible and a visible parent: drawn"
    );
    assert_eq!(visible(3), Some(false));
    assert_eq!(visible(4), Some(false), "its only parent is invisible");
}

/// The promoted features gate on `minVersion`, never on `version`.
///
/// An asset that declares `"version": "2.1"` and nothing else still means its
/// promoted features in their extension form. A consumer that read `version`
/// here would turn on core behaviour the file never asked for.
#[test]
fn the_promoted_features_gate_on_min_version() {
    assert!(!read(serde_json::json!({ "asset": asset(None) })).targets_2_1());
    assert!(
        !read(serde_json::json!({ "asset": { "version": "2.1" } })).targets_2_1(),
        "version alone has not asked for 2.1"
    );
    assert!(read(serde_json::json!({ "asset": asset(Some("2.1")) })).targets_2_1());
    assert!(
        read(serde_json::json!({ "asset": { "version": "2.1", "minVersion": "2.2" } }))
            .targets_2_1(),
        "a later minimum is still at least 2.1"
    );
    assert!(
        !read(serde_json::json!({ "asset": { "version": "2.1", "minVersion": "2" } }))
            .targets_2_1(),
        "not two numbers and a dot: no answer rather than a guess"
    );
}

/// A box bounding volume takes half the shape's size, scaled.
#[test]
fn a_box_bounding_volume_is_half_its_size() {
    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "shapes": [{ "type": "box", "box": { "size": [2.0, 4.0, 6.0] } }],
        "nodes": [{
            "boundingVolume": { "shape": 0, "translation": [1.0, 2.0, 3.0] },
        }],
    }));
    let node = gltf.nodes().next().expect("one node");
    match node.bounding_volume().expect("a box") {
        gltf::scene::BoundingVolume::Box {
            half_extents,
            translation,
            ..
        } => {
            assert_eq!(half_extents, [1.0, 2.0, 3.0]);
            assert_eq!(translation, [1.0, 2.0, 3.0]);
        }
        other => panic!("expected a box, got {other:?}"),
    }
}

/// A sphere under a non-uniform scale takes the widest axis.
///
/// It is an ellipsoid, and the returned shape is not one. Taking the widest
/// axis keeps the volume containing its subtree; an average would make it too
/// small, and a bounding volume that is too small culls away geometry that
/// should have drawn — a hole in the picture. Too large only costs a draw.
#[test]
fn a_scaled_sphere_takes_its_widest_axis() {
    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "shapes": [{ "type": "sphere", "sphere": { "radius": 1.0 } }],
        "nodes": [{ "boundingVolume": { "shape": 0, "scale": [2.0, 0.5, -3.0] } }],
    }));
    let node = gltf.nodes().next().expect("one node");
    match node.bounding_volume().expect("a sphere") {
        gltf::scene::BoundingVolume::Sphere { radius, .. } => {
            assert_eq!(radius, 3.0, "the widest axis, and its magnitude");
        }
        other => panic!("expected a sphere, got {other:?}"),
    }
}

/// Only a box and a sphere may be a bounding volume.
///
/// The other five shapes exist for physics and collision; a renderer that
/// culled against a plane would cull away half the world.
#[test]
fn only_a_box_and_a_sphere_bound_a_node() {
    for kind in [
        "capsule",
        "cylinder",
        "convexMesh",
        "mesh",
        "plane",
        "teapot",
    ] {
        let gltf = read(serde_json::json!({
            "asset": asset(Some("2.1")),
            "shapes": [{ "type": kind }],
            "nodes": [{ "boundingVolume": { "shape": 0 } }],
        }));
        let node = gltf.nodes().next().expect("one node");
        assert!(
            node.bounding_volume().is_none(),
            "{kind} is carried, but it is not a bounding volume"
        );
    }
}

/// A bounding volume naming a shape that is not there is no volume, and no
/// panic.
#[test]
fn a_bounding_volume_without_its_shape_is_none() {
    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "nodes": [{ "boundingVolume": { "shape": 7 } }],
    }));
    assert!(gltf
        .nodes()
        .next()
        .expect("one node")
        .bounding_volume()
        .is_none());
}

/// `emissiveStrength` defaults to 1.0, and a value the specification does not
/// allow reads as that default rather than as itself.
#[test]
fn emissive_strength_defaults_to_one_and_refuses_the_impossible() {
    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "materials": [
            {},
            { "emissiveStrength": 4.0 },
            { "emissiveStrength": 0.0 },
            { "emissiveStrength": -1.0 },
        ],
    }));
    let strengths: Vec<f32> = gltf.materials().map(|m| m.emissive_strength()).collect();
    assert_eq!(
        strengths,
        [1.0, 4.0, 0.0, 1.0],
        "absent and negative both read as 1.0, which is glTF 2.0's behaviour"
    );
}

/// The unique-identifier rules, which exist because the keys come from a file.
#[test]
fn unique_ids_are_checked_against_both_rules() {
    use gltf::json::unique_ids::{is_valid_id, is_valid_pointer};

    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "nodes": [{}],
        "uniqueIds": {
            "roof-left": { "pointer": "/nodes/0" },
            "a/b": { "pointer": "/nodes/0" },
            "other": { "pointer": "/uniqueIds/roof-left" },
        },
    }));
    let ids = gltf.unique_ids().expect("the asset has some");
    assert_eq!(ids.len(), 3, "every entry is carried, sound or not");

    let bad: Vec<&str> = ids.invalid().map(|(id, _)| id.as_str()).collect();
    assert_eq!(
        bad,
        ["a/b", "other"],
        "a slash in the key, and a pointer into uniqueIds"
    );

    assert!(is_valid_id("roof-left"));
    assert!(!is_valid_id("a b"), "a space is in the forbidden set");
    assert!(is_valid_pointer("/meshes/0"));
    assert!(!is_valid_pointer("/uniqueIds/x"));
}

/// `files` and `externalAssets` are read, and a file names exactly one source.
#[test]
fn a_file_names_exactly_one_source() {
    use gltf::json::file::FileSource;

    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "buffers": [{ "byteLength": 4 }],
        "bufferViews": [{ "buffer": 0, "byteLength": 4 }],
        "files": [
            { "mimeType": "model/gltf+json", "uri": "other.gltf" },
            { "mimeType": "model/gltf-binary", "bufferView": 0 },
            { "mimeType": "model/gltf+json" },
            { "mimeType": "model/gltf+json", "uri": "a.gltf", "bufferView": 0 },
        ],
        "externalAssets": [{ "file": 0 }, { "file": 1 }],
        "nodes": [{ "externalAsset": 0 }],
    }));

    let sources: Vec<Option<FileSource>> = gltf.files().map(|f| f.source()).collect();
    assert_eq!(
        sources,
        [
            Some(FileSource::Uri),
            Some(FileSource::BufferView),
            None,
            None,
        ],
        "neither and both are each no source at all"
    );
    assert_eq!(gltf.external_assets().count(), 2);

    let node = gltf.nodes().next().expect("one node");
    let external = node.external_asset().expect("the node names one");
    assert_eq!(external.file.value(), 0);
}

/// A media type is whatever the file says, because glTF 2.1 allows a custom
/// one — so an unrecognized media type is well-formed, not malformed.
#[test]
fn a_custom_media_type_is_well_formed() {
    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "files": [{ "mimeType": "application/x-something-nobody-has-heard-of",
                    "uri": "a.bin" }],
    }));
    let file = gltf.files().next().expect("one file");
    assert_eq!(
        file.mime_type.0,
        "application/x-something-nobody-has-heard-of"
    );
}

/// The asset's thumbnail resolves to an image.
#[test]
fn a_thumbnail_resolves_to_an_image() {
    let gltf = read(serde_json::json!({
        "asset": { "version": "2.1", "minVersion": "2.1", "thumbnail": 1 },
        "images": [{ "uri": "a.png" }, { "uri": "thumb.png" }],
    }));
    let thumb = gltf.thumbnail().expect("the asset names one");
    assert_eq!(thumb.index(), 1);

    let none = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "images": [{ "uri": "a.png" }],
    }));
    assert!(none.thumbnail().is_none());
}

/// Several scenes are deprecated at glTF 2.1 but still read, and `scene` is
/// still honoured.
///
/// "SHOULD" is not "MUST": an asset that carries two is still an asset, and
/// refusing it would lose a picture over a style guide.
#[test]
fn several_scenes_are_deprecated_but_still_read() {
    let gltf = read(serde_json::json!({
        "asset": asset(Some("2.1")),
        "scene": 1,
        "scenes": [{ "nodes": [] }, { "nodes": [0] }],
        "nodes": [{}],
    }));
    assert_eq!(gltf.scenes().count(), 2);
    assert_eq!(
        gltf.default_scene().map(|s| s.index()),
        Some(1),
        "`scene` still says which one"
    );
}
