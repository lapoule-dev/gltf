//! What reading a glTF costs, stage by stage.
//!
//! Every figure from this bench is read against `control/slice`, which does
//! work no optimisation in this crate can touch. A change figure without the
//! control's own drift beside it is not readable: measured across two CI runs,
//! a stage like it came out 43% faster for no reason at all.

use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;

/// A glb of `vertices` positions, quantized or not, with indices.
fn tile(vertices: usize, quantized: bool) -> Vec<u8> {
    let side = (vertices as f64).sqrt() as usize;
    let count = side * side;

    let mut bin: Vec<u8> = Vec::new();
    for i in 0..count {
        let (x, y) = ((i % side) as f32, (i / side) as f32);
        if quantized {
            let q = |v: f32| ((v / side as f32 * 32767.0) as i16).to_le_bytes();
            bin.extend_from_slice(&q(x));
            bin.extend_from_slice(&q(y));
            bin.extend_from_slice(&q(0.0));
            bin.extend_from_slice(&[0, 0]); // to four bytes
        } else {
            for v in [x, y, 0.0f32] {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    let positions_len = bin.len();
    let quads = side.saturating_sub(1);
    for r in 0..quads {
        for c in 0..quads {
            let i = (r * side + c) as u32;
            for v in [i, i + 1, i + side as u32, i + 1, i + side as u32 + 1] {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    let indices_len = bin.len() - positions_len;

    let component = if quantized { 5122 } else { 5126 };
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
"nodes":[{{"mesh":0}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],
"buffers":[{{"byteLength":{total}}}],
"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{pos}}},
{{"buffer":0,"byteOffset":{pos},"byteLength":{idx}}}],
"accessors":[{{"bufferView":0,"componentType":{component},"normalized":{norm},"count":{count},"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},
{{"bufferView":1,"componentType":5125,"count":{indices},"type":"SCALAR"}}]}}"#,
        total = bin.len(),
        pos = positions_len,
        idx = indices_len,
        count = count,
        indices = indices_len / 4,
        norm = quantized,
    );

    let pad = |len: usize| (4 - len % 4) % 4;
    let json_len = json.len() + pad(json.len());
    let bin_len = bin.len() + pad(bin.len());
    let mut out = Vec::with_capacity(28 + json_len + bin_len);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&((28 + json_len + bin_len) as u32).to_le_bytes());
    out.extend_from_slice(&(json_len as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(json.as_bytes());
    out.extend(vec![b' '; pad(json.len())]);
    out.extend_from_slice(&(bin_len as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out.extend(vec![0u8; pad(bin.len())]);
    out
}

/// Tile sizes: a terrain patch, a photogrammetry tile, and a large one.
const SIZES: &[usize] = &[1_089, 20_000, 200_000];

fn stages(c: &mut Criterion) {
    let mut g = c.benchmark_group("gltf");
    for &n in SIZES {
        let glb = tile(n, false);

        // THE CONTROL. Splitting the container is a few slices and a header
        // read. Nothing being optimised reaches it, so whatever it reports is
        // this run's own drift, and every other figure is read against it.
        g.bench_function(format!("control/slice/{n}"), |b| {
            b.iter(|| gltf::Glb::from_slice(black_box(&glb)).expect("a container"))
        });

        g.bench_function(format!("document/{n}"), |b| {
            b.iter(|| {
                gltf::Gltf::from_slice_without_validation(black_box(&glb)).expect("a document")
            })
        });

        let doc = gltf::Gltf::from_slice_without_validation(&glb).expect("a document");
        g.bench_function(format!("buffers/{n}"), |b| {
            b.iter(|| {
                gltf::resolve::buffers(black_box(&doc.document), black_box(&doc.chunks), |_| None)
                    .expect("every buffer is in a chunk")
            })
        });

        g.bench_function(format!("json_chunk/{n}"), |b| {
            b.iter(|| black_box(&doc).json_chunk().expect("a container").len())
        });
    }
    g.finish();
}

fn attributes(c: &mut Criterion) {
    let mut g = c.benchmark_group("gltf");
    for &n in SIZES {
        for (name, quantized) in [("f32", false), ("snorm16", true)] {
            let glb = tile(n, quantized);
            let doc = gltf::Gltf::from_slice_without_validation(&glb).expect("a document");
            let buffers = gltf::resolve::buffers(&doc.document, &doc.chunks, |_| None)
                .expect("every buffer is in a chunk")
                .into_iter()
                .map(|b| gltf::buffer::Data(b.into_owned()))
                .collect::<Vec<_>>();

            g.bench_function(format!("positions/{name}/{n}"), |b| {
                b.iter(|| {
                    let mesh = doc.document.meshes().next().expect("a mesh");
                    let primitive = mesh.primitives().next().expect("a primitive");
                    let reader = primitive.reader(|buf| buffers.get(buf.index()).map(|d| &*d.0));
                    reader
                        .read_positions()
                        .expect("positions")
                        .map(|p| black_box(p[0]))
                        .count()
                })
            });
        }
    }
    g.finish();
}

criterion_group!(benches, stages, attributes);
criterion_main!(benches);
