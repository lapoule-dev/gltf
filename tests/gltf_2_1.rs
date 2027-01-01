//! What glTF 2.1 adds, read back from JSON.
//!
//! These are about the parts a consumer gets wrong quietly: a default that is
//! `true` rather than zero, a version that gates on `minVersion` and not
//! `version`, a bounding volume that must never come out smaller than the
//! thing it bounds, and identifiers that come from a file.

use gltf::Gltf;

/// Reads `json` as a glTF asset, without the strict validator.
/// A glTF 2.0 container holding this JSON and, when given, a `BIN` chunk.
fn glb_v2(json: &[u8], bin: &[u8]) -> Vec<u8> {
    let pad = |len: usize| (4 - len % 4) % 4;
    let json_len = json.len() + pad(json.len());
    let bin_len = if bin.is_empty() {
        0
    } else {
        bin.len() + pad(bin.len())
    };
    let total = 12 + 8 + json_len + if bin_len == 0 { 0 } else { 8 + bin_len };

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());

    out.extend_from_slice(&(json_len as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(json);
    out.extend(vec![b' '; pad(json.len())]);

    if bin_len != 0 {
        out.extend_from_slice(&(bin_len as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(bin);
        out.extend(vec![0u8; pad(bin.len())]);
    }
    out
}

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

/// A material naming a texture the document does not hold answers `None`.
///
/// It panicked, and this is reachable from any tile: a producer that drops a
/// texture without renumbering the materials that pointed at it writes exactly
/// this file. Seventeen accessors shared the fault -- every texture a material
/// can name.
#[test]
fn a_material_naming_a_missing_texture_answers_none() {
    let json = serde_json::json!({
        "asset": { "version": "2.0" },
        "materials": [{
            "pbrMetallicRoughness": {
                "baseColorTexture": { "index": 0 },
                "metallicRoughnessTexture": { "index": 3 },
            },
            "normalTexture": { "index": 1 },
            "occlusionTexture": { "index": 2 },
            "emissiveTexture": { "index": 9 },
        }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");
    let material = doc.materials().next().expect("the material is there");

    assert!(material
        .pbr_metallic_roughness()
        .base_color_texture()
        .is_none());
    assert!(material
        .pbr_metallic_roughness()
        .metallic_roughness_texture()
        .is_none());
    assert!(material.normal_texture().is_none());
    assert!(material.occlusion_texture().is_none());
    assert!(material.emissive_texture().is_none());
}

/// An alpha mode this crate does not know reads as `Opaque`, not a panic.
#[test]
fn an_unknown_alpha_mode_reads_as_opaque() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "materials": [{ "alphaMode": "SOMETHING_ELSE" }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");
    let material = doc.materials().next().expect("the material is there");

    assert_eq!(material.alpha_mode(), gltf::material::AlphaMode::Opaque);
    assert!(
        material.try_alpha_mode().is_none(),
        "and the caller that wants to know can still tell"
    );
}

/// A sampler with values this crate does not know falls back to the defaults.
#[test]
fn an_unknown_sampler_value_falls_back_to_the_default() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "images": [{ "uri": "a.png" }],
        "samplers": [{ "magFilter": 1, "wrapS": 2 }],
        "textures": [{ "source": 0, "sampler": 0 }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");
    let sampler = doc
        .textures()
        .next()
        .expect("the texture is there")
        .sampler();

    assert!(sampler.mag_filter().is_none(), "a filter it does not know");
    assert_eq!(
        sampler.wrap_s(),
        gltf::texture::WrappingMode::Repeat,
        "the specification's own default"
    );
}

/// A texture naming a sampler the document does not hold gets the default one.
#[test]
fn a_texture_naming_a_missing_sampler_gets_the_default() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "images": [{ "uri": "a.png" }],
        "textures": [{ "source": 0, "sampler": 7 }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");
    let texture = doc.textures().next().expect("the texture is there");

    assert_eq!(
        texture.sampler().wrap_s(),
        gltf::texture::WrappingMode::Repeat
    );
    assert!(
        texture.try_source().is_some(),
        "and its image is still found"
    );
}

/// A texture naming an image the document does not hold answers `None`.
#[test]
fn a_texture_naming_a_missing_image_answers_none() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "textures": [{ "source": 4 }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");

    assert!(doc
        .textures()
        .next()
        .expect("the texture is there")
        .try_source()
        .is_none());
}

/// Resolving buffers does no I/O: the caller answers for every URI.
///
/// This is the reading path for a host that fetches for itself -- a browser,
/// a tile streamer -- where the importer's filesystem read is not an option
/// and a blocking decode is not either.
#[test]
fn buffers_resolve_from_bytes_the_caller_already_holds() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "buffers": [
            { "uri": "geometry.bin", "byteLength": 8 },
            { "uri": "more.bin", "byteLength": 4 },
        ],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");

    let named: Vec<&str> = gltf::resolve::buffer_uris(&doc.document)
        .map(|(_, uri)| uri)
        .collect();
    assert_eq!(named, ["geometry.bin", "more.bin"], "both, in buffer order");

    let asked = std::cell::RefCell::new(Vec::new());
    let buffers = gltf::resolve::buffers(&doc.document, &doc.chunks, |uri| {
        asked.borrow_mut().push(uri.to_owned());
        match uri {
            "geometry.bin" => Some(vec![1, 2, 3, 4, 5, 6, 7, 8]),
            "more.bin" => Some(vec![9, 9, 9, 9]),
            _ => None,
        }
    })
    .expect("every buffer was answered");

    assert_eq!(buffers.len(), 2);
    assert_eq!(&*buffers[0], &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(&*buffers[1], &[9, 9, 9, 9]);
    assert_eq!(
        *asked.borrow(),
        ["geometry.bin", "more.bin"],
        "once per URI buffer, in order"
    );
}

/// A buffer nobody supplied bytes for is an error naming that buffer.
///
/// Not a silent empty buffer: the accessors would read past it, and a document
/// whose geometry is half there is not one to draw.
#[test]
fn a_buffer_the_caller_did_not_answer_is_reported() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "buffers": [{ "uri": "absent.bin", "byteLength": 4 }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");

    let err = gltf::resolve::buffers(&doc.document, &doc.chunks, |_| None)
        .expect_err("the buffer did not arrive");
    assert!(
        matches!(err, gltf::Error::MissingExternalBuffer(0)),
        "naming the buffer: {err}"
    );
}

/// A buffer short of its own `byteLength` is refused, fetched or not.
#[test]
fn a_short_external_buffer_is_refused() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "buffers": [{ "uri": "short.bin", "byteLength": 64 }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");

    let err = gltf::resolve::buffers(&doc.document, &doc.chunks, |_| Some(vec![0; 8]))
        .expect_err("eight bytes is not sixty-four");
    assert!(
        matches!(err, gltf::Error::BufferLength { buffer: 0, .. }),
        "naming the buffer: {err}"
    );
}

/// The images a document keeps in other files are listed, in image order.
#[test]
fn the_images_in_other_files_are_listed() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "buffers": [{ "byteLength": 4 }],
        "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 4 }],
        "images": [
            { "uri": "colour.png" },
            { "bufferView": 0, "mimeType": "image/png" },
            { "uri": "normals.webp" },
        ],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");

    let named: Vec<(usize, &str)> = gltf::resolve::image_uris(&doc.document).collect();
    assert_eq!(
        named,
        [(0, "colour.png"), (2, "normals.webp")],
        "the one in a buffer view names no URI"
    );
}

/// The main JSON chunk is readable without splitting the container again.
#[test]
fn the_main_json_chunk_is_there_to_read() {
    let json = serde_json::json!({ "asset": { "version": "2.1" } });
    let glb = glb_v2(&json.to_string().into_bytes(), &[]);
    let doc = gltf::Gltf::from_slice_without_validation(&glb).expect("the document reads");

    let raw = doc.json_chunk().expect("a container was read");
    let parsed: serde_json::Value = serde_json::from_slice(raw).expect("it is the JSON");
    assert_eq!(parsed["asset"]["version"], "2.1");

    let plain = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");
    assert!(
        plain.json_chunk().is_none(),
        "a glTF read as JSON has no container at all"
    );
}

/// An extension's emissive strength overrides the core property.
///
/// The specification has an extension's property override the core one of the
/// same name, and a glTF 2.0 asset has nowhere else to put it. Reading only
/// the core property made a 2.0 asset that carries the extension emit nothing
/// extra at all.
#[cfg(feature = "KHR_materials_emissive_strength")]
#[test]
fn the_extension_overrides_the_core_emissive_strength() {
    let gltf = read(serde_json::json!({
        "asset": { "version": "2.0" },
        "materials": [
            { "extensions": { "KHR_materials_emissive_strength": { "emissiveStrength": 4.0 } } },
            {
                "emissiveStrength": 2.0,
                "extensions": { "KHR_materials_emissive_strength": { "emissiveStrength": 7.0 } },
            },
            { "emissiveStrength": 3.0 },
            { "extensions": { "KHR_materials_emissive_strength": { "emissiveStrength": -1.0 } } },
        ],
    }));
    let strengths: Vec<f32> = gltf.materials().map(|m| m.emissive_strength()).collect();

    assert_eq!(
        strengths,
        [4.0, 7.0, 3.0, 1.0],
        "the extension where there is one, the core where there is not, \
         and the default for a value the schema does not allow"
    );
    assert_eq!(
        gltf.materials()
            .map(|m| m.emissive_strength_from_extension())
            .collect::<Vec<_>>(),
        [Some(4.0), Some(7.0), None, Some(-1.0)],
        "and the raw extension value is still reachable"
    );
}

/// A buffer that came from a container chunk is not copied.
///
/// It was, and it was the most expensive thing resolving a buffer did: a large
/// tile's `BIN` chunk is megabytes, and every one of them went through a
/// `to_vec`. The container aligns its chunks to four bytes already, so there
/// is nothing to pad and nothing to copy.
#[test]
fn a_buffer_from_a_chunk_is_borrowed_not_copied() {
    let bin: Vec<u8> = (0..64u8).collect();
    let json = serde_json::json!({
        "asset": { "version": "2.0" },
        "buffers": [{ "byteLength": 64 }],
    });
    let glb = glb_v2(&json.to_string().into_bytes(), &bin);
    let doc = gltf::Gltf::from_slice_without_validation(&glb).expect("the document reads");

    let buffers = gltf::resolve::buffers(&doc.document, &doc.chunks, |_| None)
        .expect("the buffer is in the chunk");

    assert!(
        matches!(buffers[0], std::borrow::Cow::Borrowed(_)),
        "the chunk's bytes are handed back as they are"
    );
    assert_eq!(&*buffers[0], &bin[..], "and they are the right bytes");
}

/// A buffer that needs padding is copied, because it has to be.
///
/// The borrow is an optimisation, not a promise: a buffer whose bytes do not
/// reach a multiple of four is padded, and padding means owning.
#[test]
fn a_buffer_that_needs_padding_is_owned() {
    let json = serde_json::json!({
        "asset": { "version": "2.1" },
        "buffers": [{ "uri": "odd.bin", "byteLength": 5 }],
    });
    let doc = gltf::Gltf::from_slice_without_validation(json.to_string().as_bytes())
        .expect("the document reads");

    let buffers = gltf::resolve::buffers(&doc.document, &doc.chunks, |_| Some(vec![1, 2, 3, 4, 5]))
        .expect("five bytes, padded to eight");

    assert_eq!(
        &*buffers[0],
        &[1, 2, 3, 4, 5, 0, 0, 0],
        "padded with zeroes, as the importer pads"
    );
}
