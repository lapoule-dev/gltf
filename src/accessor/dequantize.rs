//! Reading a vertex attribute as `f32` whatever component type holds it.
//!
//! glTF 2.0 named one component type per attribute semantic: a `POSITION` was
//! `float32` and nothing else, so a reader could hand back
//! [`Iter`](crate::accessor::Iter)`<[f32; 3]>` and be done. glTF 2.1 promotes
//! `KHR_mesh_quantization` into the core, and a `POSITION` may now be held in
//! any of eight integer types besides `float32`, a `NORMAL` or `TANGENT` in
//! `snorm8` or `snorm16`, and a `TEXCOORD_n` in six integer types.
//!
//! The item type does not change — a caller still reads `[f32; 3]` — only
//! what it is read *from*. Which types a given semantic may use is a question
//! about the asset's declared minimum version, and belongs to the consumer:
//! this module reads whatever the accessor says and converts it.
//!
//! # Conversion
//!
//! An integer component with `normalized` set is brought to [0, 1] unsigned or
//! [-1, 1] signed, by the formulas the specification gives:
//!
//! | Component | Normalized value |
//! |---|---|
//! | `snorm8` | `max(c / 127, -1)` |
//! | `unorm8` | `c / 255` |
//! | `snorm16` | `max(c / 32767, -1)` |
//! | `unorm16` | `c / 65535` |
//!
//! Any other integer, normalized or not, is converted as it is — the integers
//! an asset quantizes against a node scale among them. `normalized` cannot be
//! set on the remaining types, and
//! [`Accessor::is_normalized`](crate::Accessor::is_normalized) already answers
//! `false` for them, so nothing here has to re-check.
//!
//! `float64` and the 64-bit integers narrow to `f32`, losing what f32 cannot
//! hold. That is the cost of an attribute read into a renderer's vertex
//! buffer; a consumer that needs the full range reads the accessor itself.

use crate::accessor::{DataType, Iter};

/// One component of an attribute, converted.
#[inline]
fn norm_i8(v: i8) -> f32 {
    (f32::from(v) / 127.0).max(-1.0)
}

#[inline]
fn norm_u8(v: u8) -> f32 {
    f32::from(v) / 255.0
}

#[inline]
fn norm_i16(v: i16) -> f32 {
    (f32::from(v) / 32767.0).max(-1.0)
}

#[inline]
fn norm_u16(v: u16) -> f32 {
    f32::from(v) / 65535.0
}

/// `bits` read as an IEEE 754 binary16, widened to `f32`.
#[inline]
fn from_f16(bits: u16) -> f32 {
    half::f16::from_bits(bits).to_f32()
}

macro_rules! dequantizing {
    ($(#[$meta:meta])* $name:ident, $n:literal) => {
        $(#[$meta])*
        ///
        /// Yields the attribute as `f32`, whatever component type holds it;
        /// see the [module documentation](self) for the conversion.
        #[derive(Clone, Debug)]
        pub enum $name<'a> {
            /// `sint8`, or `snorm8` when the flag is set.
            I8(Iter<'a, [i8; $n]>, bool),
            /// `uint8`, or `unorm8` when the flag is set.
            U8(Iter<'a, [u8; $n]>, bool),
            /// `sint16`, or `snorm16` when the flag is set.
            I16(Iter<'a, [i16; $n]>, bool),
            /// `uint16`, or `unorm16` when the flag is set.
            U16(Iter<'a, [u16; $n]>, bool),
            /// `sint32`.
            I32(Iter<'a, [i32; $n]>),
            /// `uint32`.
            U32(Iter<'a, [u32; $n]>),
            /// `float32`: handed through unchanged.
            F32(Iter<'a, [f32; $n]>),
            /// `float64`, narrowed.
            F64(Iter<'a, [f64; $n]>),
            /// `float16`, read as the `u16` holding its bits.
            F16(Iter<'a, [u16; $n]>),
            /// `sint64`, narrowed.
            I64(Iter<'a, [i64; $n]>),
            /// `uint64`, narrowed.
            U64(Iter<'a, [u64; $n]>),
        }

        impl<'s> $name<'s> {
            /// Reads the attribute `accessor` describes, or `None` when its
            /// component type is one this crate does not know, or when the
            /// accessor's element is not as wide as that type says.
            pub fn new<'a, F>(
                accessor: crate::Accessor<'a>,
                get_buffer_data: F,
            ) -> Option<$name<'s>>
            where
                F: Clone + Fn(crate::Buffer<'a>) -> Option<&'s [u8]>,
            {
                let normalized = accessor.is_normalized();
                Some(match accessor.component_type()? {
                    DataType::I8 => $name::I8(Iter::new(accessor, get_buffer_data)?, normalized),
                    DataType::U8 => $name::U8(Iter::new(accessor, get_buffer_data)?, normalized),
                    DataType::I16 => $name::I16(Iter::new(accessor, get_buffer_data)?, normalized),
                    DataType::U16 => $name::U16(Iter::new(accessor, get_buffer_data)?, normalized),
                    DataType::I32 => $name::I32(Iter::new(accessor, get_buffer_data)?),
                    DataType::U32 => $name::U32(Iter::new(accessor, get_buffer_data)?),
                    DataType::F32 => $name::F32(Iter::new(accessor, get_buffer_data)?),
                    DataType::F64 => $name::F64(Iter::new(accessor, get_buffer_data)?),
                    DataType::F16 => $name::F16(Iter::new(accessor, get_buffer_data)?),
                    DataType::I64 => $name::I64(Iter::new(accessor, get_buffer_data)?),
                    DataType::U64 => $name::U64(Iter::new(accessor, get_buffer_data)?),
                })
            }
        }

        impl ExactSizeIterator for $name<'_> {}
        impl Iterator for $name<'_> {
            type Item = [f32; $n];

            fn next(&mut self) -> Option<Self::Item> {
                match self {
                    $name::I8(i, true) => i.next().map(|v| v.map(norm_i8)),
                    $name::I8(i, false) => i.next().map(|v| v.map(f32::from)),
                    $name::U8(i, true) => i.next().map(|v| v.map(norm_u8)),
                    $name::U8(i, false) => i.next().map(|v| v.map(f32::from)),
                    $name::I16(i, true) => i.next().map(|v| v.map(norm_i16)),
                    $name::I16(i, false) => i.next().map(|v| v.map(f32::from)),
                    $name::U16(i, true) => i.next().map(|v| v.map(norm_u16)),
                    $name::U16(i, false) => i.next().map(|v| v.map(f32::from)),
                    $name::I32(i) => i.next().map(|v| v.map(|c| c as f32)),
                    $name::U32(i) => i.next().map(|v| v.map(|c| c as f32)),
                    $name::F32(i) => i.next(),
                    $name::F64(i) => i.next().map(|v| v.map(|c| c as f32)),
                    $name::F16(i) => i.next().map(|v| v.map(from_f16)),
                    $name::I64(i) => i.next().map(|v| v.map(|c| c as f32)),
                    $name::U64(i) => i.next().map(|v| v.map(|c| c as f32)),
                }
            }

            fn size_hint(&self) -> (usize, Option<usize>) {
                match self {
                    $name::I8(i, _) => i.size_hint(),
                    $name::U8(i, _) => i.size_hint(),
                    $name::I16(i, _) => i.size_hint(),
                    $name::U16(i, _) => i.size_hint(),
                    $name::I32(i) => i.size_hint(),
                    $name::U32(i) => i.size_hint(),
                    $name::F32(i) => i.size_hint(),
                    $name::F64(i) => i.size_hint(),
                    $name::F16(i) => i.size_hint(),
                    $name::I64(i) => i.size_hint(),
                    $name::U64(i) => i.size_hint(),
                }
            }
        }
    };
}

dequantizing!(
    /// A two-component vertex attribute: a texture coordinate.
    Dequantize2,
    2
);
dequantizing!(
    /// A three-component vertex attribute: a position, a normal, a colour.
    Dequantize3,
    3
);
dequantizing!(
    /// A four-component vertex attribute: a tangent, a colour with alpha.
    Dequantize4,
    4
);

#[cfg(test)]
mod tests {
    use super::*;

    /// The specification's normalization formulas, at the ends and the middle
    /// of each range. The signed ones are asymmetric on purpose: the most
    /// negative value clamps to -1 rather than reaching -1.0039…
    #[test]
    fn the_normalization_formulas_are_the_specifications() {
        assert_eq!(norm_u8(0), 0.0);
        assert_eq!(norm_u8(255), 1.0);
        assert_eq!(norm_u16(0), 0.0);
        assert_eq!(norm_u16(65535), 1.0);

        assert_eq!(norm_i8(127), 1.0);
        assert_eq!(norm_i8(0), 0.0);
        assert_eq!(norm_i8(-127), -1.0);
        assert_eq!(
            norm_i8(-128),
            -1.0,
            "the extra step clamps, it does not wrap"
        );

        assert_eq!(norm_i16(32767), 1.0);
        assert_eq!(norm_i16(0), 0.0);
        assert_eq!(norm_i16(-32767), -1.0);
        assert_eq!(norm_i16(-32768), -1.0);
    }

    /// Half-precision, at the values whose f32 twin is exact.
    #[test]
    fn half_precision_widens_exactly() {
        assert_eq!(from_f16(0x0000), 0.0);
        assert_eq!(from_f16(0x3c00), 1.0);
        assert_eq!(from_f16(0xbc00), -1.0);
        assert_eq!(from_f16(0x4000), 2.0);
        assert_eq!(from_f16(0x3800), 0.5);
        assert!(from_f16(0x7c00).is_infinite());
        assert!(from_f16(0x7e00).is_nan());
    }
}
