//! The GLB container, versions 2 and 3.
//!
//! Version 3 is new in glTF 2.1 and is not version 2 with wider numbers. It
//! **reorders the chunk header**: version 2 writes `uint32 chunkLength,
//! uint32 chunkType`, version 3 writes `uint32 chunkType, uint32
//! chunkEncoding, uint64 chunkLength`. A reader that only widened the
//! integers would read a length where a type is. The other differences:
//!
//! | | version 2 | version 3 |
//! |---|---|---|
//! | file length | `uint32` | `uint64`, high bit clear |
//! | alignment | 4 bytes | 8 bytes |
//! | JSON chunks | exactly one, first | one or more, first is the main one |
//! | chunks before JSON | none | any non-JSON chunk may precede it |
//! | BIN chunks | at most one, second | any number, in any order |
//! | chunk encoding | — | `uint32`, 0 is plain |
//!
//! Everything a chunk header declares comes from a file, and on a 32-bit
//! target — wasm among them — a `uint64` length cannot even be held. Each is
//! therefore converted with `try_from` and bounds-checked against what is
//! actually left, never trusted and never cast.
//!
//! Writing still emits version 2: it is what every reader in the ecosystem
//! accepts, and nothing is gained by writing a container that fewer of them
//! can open.

use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use std::borrow::Cow;
use std::{fmt, io};

/// The GLB header, as it is on disk: magic, version, length.
const HEADER_LEN: usize = 12;

/// A version 2 chunk header, as it is on disk: length, type.
const CHUNK_HEADER_V2_LEN: usize = 8;

/// A version 3 chunk header, as it is on disk: type, encoding, length.
const CHUNK_HEADER_V3_LEN: usize = 16;

/// The `chunkType` of a JSON chunk, `b"JSON"`.
pub const JSON: [u8; 4] = *b"JSON";

/// The `chunkType` of a binary buffer chunk, `b"BIN\0"`.
pub const BIN: [u8; 4] = *b"BIN\0";

/// The only `chunkEncoding` glTF 2.1 defines: the bytes as they are.
pub const ENCODING_PLAIN: u32 = 0;

/// Represents a Glb loader error.
#[derive(Debug)]
pub enum Error {
    /// Io error occured.
    Io(::std::io::Error),
    /// Unsupported version.
    Version(u32),
    /// Magic says that file is not glTF.
    Magic([u8; 4]),
    /// Length specified in GLB header exceeeds that of slice.
    Length {
        /// length specified in GLB header.
        length: u64,
        /// Actual length of data read.
        length_read: usize,
    },
    /// Stream ended before we could read the chunk.
    ChunkLength {
        /// chunkType error happened at.
        ty: [u8; 4],
        /// chunkLength.
        length: u64,
        /// Actual length of data read.
        length_read: usize,
    },
    /// Chunk of this chunkType was not expected.
    ChunkType([u8; 4]),
    /// Unknown chunk type.
    UnknownChunkType([u8; 4]),
    /// The file holds no JSON chunk, or its main one cannot be read.
    ///
    /// A version 3 file may carry several, and the first is the main one; a
    /// file whose main JSON chunk has an encoding this crate does not know is
    /// refused whole, because nothing in it can be read without it.
    NoJsonChunk,
    /// A chunk declares an encoding this crate does not know.
    ///
    /// The specification requires an unknown encoding to be refused rather
    /// than guessed at: the bytes are not what they appear to be.
    UnknownChunkEncoding {
        /// The chunk's type.
        ty: [u8; 4],
        /// The encoding it declared.
        encoding: u32,
    },
}

/// One chunk of a `.glb` file.
#[derive(Clone, Debug)]
pub struct Chunk<'a> {
    /// The four bytes naming what the chunk holds: [`JSON`], [`BIN`], or
    /// something an extension defines.
    pub ty: [u8; 4],
    /// How the bytes are encoded. [`ENCODING_PLAIN`] means as they are.
    ///
    /// Always [`ENCODING_PLAIN`] in a version 2 file, which has no such field.
    pub encoding: u32,
    /// The chunk's bytes, with any padding already removed.
    pub data: Cow<'a, [u8]>,
}

impl Chunk<'_> {
    /// Whether this chunk's bytes can be read as they are.
    pub fn is_plain(&self) -> bool {
        self.encoding == ENCODING_PLAIN
    }

    /// Whether this chunk holds the document's JSON.
    pub fn is_json(&self) -> bool {
        self.ty == JSON
    }

    /// Whether this chunk holds binary payload.
    pub fn is_bin(&self) -> bool {
        self.ty == BIN
    }
}

/// Binary glTF contents.
#[derive(Clone, Debug)]
pub struct Glb<'a> {
    /// The header section of the `.glb` file.
    pub header: Header,
    /// The JSON section of the `.glb` file.
    ///
    /// The main JSON chunk: the first one, in a version 3 file that carries
    /// several.
    pub json: Cow<'a, [u8]>,
    /// The optional BIN section of the `.glb` file.
    ///
    /// The first [`BIN`] chunk. A version 3 file may hold several, in any
    /// order; reach the rest through [`Glb::chunks`].
    pub bin: Option<Cow<'a, [u8]>>,
    /// Every chunk, in the order the file holds them.
    ///
    /// glTF 2.1's `buffer.chunk` is an index into this. A buffer that names
    /// neither a chunk nor a URI refers to chunk 1, which in a version 2 file
    /// is the `BIN` chunk.
    pub chunks: Vec<Chunk<'a>>,
}

/// The header section of a .glb file.
#[derive(Copy, Clone, Debug)]
pub struct Header {
    /// Must be `b"glTF"`.
    pub magic: [u8; 4],
    /// `2` or `3`.
    pub version: u32,
    /// Must match the length of the parent .glb file.
    ///
    /// A `u64` since version 3, which widened it. Its high bit must be clear,
    /// so the greatest a file may declare is 2^63 − 1.
    pub length: u64,
}

/// GLB chunk type.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ChunkType {
    /// `JSON` chunk.
    Json,
    /// `BIN` chunk.
    Bin,
}

impl Header {
    fn from_reader<R: io::Read>(mut reader: R) -> Result<Self, Error> {
        use self::Error::Io;
        let mut magic = [0; 4];
        reader.read_exact(&mut magic).map_err(Io)?;
        if &magic != b"glTF" {
            return Err(Error::Magic(magic));
        }
        let version = reader.read_u32::<LittleEndian>().map_err(Io)?;
        // Version 2 wrote a `uint32` length, version 3 a `uint64`. The caller
        // decides what to do about an unsupported version, so an unknown one
        // is read as a version 2 header rather than guessed wider: reading
        // eight bytes where four were written would consume a chunk header.
        let length = if version >= 3 {
            let length = reader.read_u64::<LittleEndian>().map_err(Io)?;
            // "The most significant bit MUST be 0", which keeps the length
            // representable as a signed 64-bit integer everywhere.
            if length & (1 << 63) != 0 {
                return Err(Error::Length {
                    length,
                    length_read: 0,
                });
            }
            length
        } else {
            u64::from(reader.read_u32::<LittleEndian>().map_err(Io)?)
        };
        Ok(Self {
            magic,
            version,
            length,
        })
    }

    /// The length of this header on disk.
    fn size_of(version: u32) -> usize {
        if version >= 3 {
            HEADER_LEN + 4
        } else {
            HEADER_LEN
        }
    }
}

fn align_to_multiple_of_four(n: &mut usize) {
    *n = (*n + 3) & !3;
}

/// Reads every chunk of `data`, which starts at the first chunk header.
///
/// `version` decides the header's shape, the alignment, and whether a chunk
/// carries an encoding.
fn read_chunks(mut data: &[u8], version: u32) -> Result<Vec<Chunk<'_>>, Error> {
    let v3 = version >= 3;
    let header_len = if v3 {
        CHUNK_HEADER_V3_LEN
    } else {
        CHUNK_HEADER_V2_LEN
    };
    let alignment = if v3 { 8 } else { 4 };
    let mut chunks = Vec::new();

    while data.len() >= header_len {
        let (head, rest) = data.split_at(header_len);
        // Sliced rather than read through `io::Read`: the header is a fixed
        // number of bytes that are already in memory, the lengths are known
        // to be there because of the loop's own condition, and there is no
        // error an `io::Read` could report. The `unwrap`s below cannot fire --
        // each slice is exactly the width of the array it fills.
        let (ty, encoding, length) = if v3 {
            let ty: [u8; 4] = head[0..4].try_into().unwrap();
            let encoding = u32::from_le_bytes(head[4..8].try_into().unwrap());
            let length = u64::from_le_bytes(head[8..16].try_into().unwrap());
            (ty, encoding, length)
        } else {
            let length = u32::from_le_bytes(head[0..4].try_into().unwrap());
            let ty: [u8; 4] = head[4..8].try_into().unwrap();
            (ty, ENCODING_PLAIN, u64::from(length))
        };

        // From a file, and on a 32-bit target a `u64` length need not even be
        // representable. `try_from`, never a cast.
        let length = usize::try_from(length).map_err(|_| Error::ChunkLength {
            ty,
            length,
            length_read: rest.len(),
        })?;
        if length > rest.len() {
            return Err(Error::ChunkLength {
                ty,
                length: length as u64,
                length_read: rest.len(),
            });
        }
        let (body, mut rest) = rest.split_at(length);
        chunks.push(Chunk {
            ty,
            encoding,
            data: body.into(),
        });

        // Version 3 excludes the padding from `chunkLength`, so it has to be
        // stepped over; version 2 includes it, so there is nothing to step.
        if v3 {
            let overshoot = length % alignment;
            if overshoot != 0 {
                let padding = alignment - overshoot;
                if padding > rest.len() {
                    break;
                }
                rest = &rest[padding..];
            }
        }
        data = rest;
    }
    Ok(chunks)
}

/// Picks the main JSON chunk and the first BIN chunk out of `chunks`.
fn main_chunks<'a>(chunks: &[Chunk<'a>]) -> Result<(Cow<'a, [u8]>, Option<Cow<'a, [u8]>>), Error> {
    // The first JSON chunk is the main one, whatever precedes it. A version 2
    // file has exactly one and it is first, so this is the same answer there.
    let json = chunks
        .iter()
        .find(|c| c.ty == JSON)
        .ok_or(Error::NoJsonChunk)?;
    if !json.is_plain() {
        // Nothing in the file can be read without the main JSON chunk, so an
        // encoding this crate does not know refuses the whole file rather
        // than just that chunk.
        return Err(Error::UnknownChunkEncoding {
            ty: json.ty,
            encoding: json.encoding,
        });
    }
    let bin = chunks
        .iter()
        .find(|c| c.ty == BIN && c.is_plain())
        .map(|c| c.data.clone());
    Ok((json.data.clone(), bin))
}

impl<'a> Glb<'a> {
    /// Writes binary glTF to a writer.
    ///
    /// Always version 2: it is what every reader in the ecosystem accepts.
    pub fn to_writer<W>(&self, mut writer: W) -> Result<(), crate::Error>
    where
        W: io::Write,
    {
        // Write GLB header
        {
            let magic = b"glTF";
            let version = 2;
            let mut length = HEADER_LEN + CHUNK_HEADER_V2_LEN + self.json.len();
            align_to_multiple_of_four(&mut length);
            if let Some(bin) = self.bin.as_ref() {
                length += CHUNK_HEADER_V2_LEN + bin.len();
                align_to_multiple_of_four(&mut length);
            }

            writer.write_all(&magic[..])?;
            writer.write_u32::<LittleEndian>(version)?;
            writer.write_u32::<LittleEndian>(length as u32)?;
        }

        // Write JSON chunk header
        {
            let magic = b"JSON";
            let mut length = self.json.len();
            align_to_multiple_of_four(&mut length);
            let padding = length - self.json.len();

            writer.write_u32::<LittleEndian>(length as u32)?;
            writer.write_all(&magic[..])?;
            writer.write_all(&self.json)?;
            for _ in 0..padding {
                writer.write_u8(0x20)?;
            }
        }

        if let Some(bin) = self.bin.as_ref() {
            let magic = b"BIN\0";
            let mut length = bin.len();
            align_to_multiple_of_four(&mut length);
            let padding = length - bin.len();

            writer.write_u32::<LittleEndian>(length as u32)?;
            writer.write_all(&magic[..])?;
            writer.write_all(bin)?;
            for _ in 0..padding {
                writer.write_u8(0)?;
            }
        }

        Ok(())
    }

    /// Writes binary glTF to a byte vector.
    pub fn to_vec(&self) -> Result<Vec<u8>, crate::Error> {
        let mut length = HEADER_LEN + CHUNK_HEADER_V2_LEN + self.json.len();
        align_to_multiple_of_four(&mut length);
        if let Some(bin) = self.bin.as_ref() {
            length += CHUNK_HEADER_V2_LEN + bin.len();
            align_to_multiple_of_four(&mut length);
        }

        let mut vec = Vec::with_capacity(length);
        self.to_writer(&mut vec as &mut dyn io::Write)?;
        Ok(vec)
    }

    /// The chunk a glTF 2.1 `buffer.chunk` index names.
    ///
    /// A buffer that names neither a chunk nor a URI refers to chunk 1, which
    /// in a version 2 file is the `BIN` chunk — so the default is the same
    /// answer as `bin` there.
    pub fn chunk(&self, index: usize) -> Option<&Chunk<'a>> {
        self.chunks.get(index)
    }

    /// Splits loaded GLB into its chunks.
    ///
    /// Reads container version 2 and version 3.
    pub fn from_slice(mut data: &'a [u8]) -> Result<Self, crate::Error> {
        let header = Header::from_reader(&mut data).map_err(crate::Error::Binary)?;
        if header.version != 2 && header.version != 3 {
            return Err(crate::Error::Binary(Error::Version(header.version)));
        }
        let declared = header
            .length
            .checked_sub(Header::size_of(header.version) as u64)
            .ok_or(crate::Error::Binary(Error::Length {
                length: header.length,
                length_read: data.len(),
            }))?;
        // The file may be shorter than it claims, which the chunk walk would
        // also catch; saying so here names the right fault.
        if declared > data.len() as u64 {
            return Err(crate::Error::Binary(Error::Length {
                length: declared,
                length_read: data.len(),
            }));
        }
        let chunks = read_chunks(data, header.version).map_err(crate::Error::Binary)?;
        let (json, bin) = main_chunks(&chunks).map_err(crate::Error::Binary)?;
        Ok(Glb {
            header,
            json,
            bin,
            chunks,
        })
    }

    /// Reads binary glTF from a generic stream of data.
    ///
    /// # Note
    ///
    /// Reading terminates early if the stream does not contain valid binary
    /// glTF.
    pub fn from_reader<R: io::Read>(mut reader: R) -> Result<Self, crate::Error> {
        let header = Header::from_reader(&mut reader).map_err(crate::Error::Binary)?;
        if header.version != 2 && header.version != 3 {
            return Err(crate::Error::Binary(Error::Version(header.version)));
        }
        let rest = header
            .length
            .checked_sub(Header::size_of(header.version) as u64)
            .ok_or(crate::Error::Binary(Error::Length {
                length: header.length,
                length_read: 0,
            }))?;
        // The length comes from the stream, and this is about to allocate it.
        // On a 32-bit target it need not even be representable.
        let rest = usize::try_from(rest).map_err(|_| {
            crate::Error::Binary(Error::Length {
                length: header.length,
                length_read: 0,
            })
        })?;
        let mut buf = vec![0; rest];
        reader
            .read_exact(&mut buf)
            .map_err(|e| crate::Error::Binary(Error::Io(e)))?;
        let chunks = read_chunks(&buf, header.version).map_err(crate::Error::Binary)?;
        let (json, bin) = main_chunks(&chunks).map_err(crate::Error::Binary)?;
        let chunks = chunks
            .into_iter()
            .map(|c| Chunk {
                ty: c.ty,
                encoding: c.encoding,
                data: c.data.into_owned().into(),
            })
            .collect();
        Ok(Glb {
            header,
            json: json.into_owned().into(),
            bin: bin.map(|b| b.into_owned().into()),
            chunks,
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}",
            match *self {
                Error::Io(ref e) => return e.fmt(f),
                Error::Version(_) => "unsupported version",
                Error::Magic(_) => "not glTF magic",
                Error::Length { .. } => "could not completely read the object",
                Error::ChunkLength { .. } => "chunk length exceeds that of slice",
                Error::ChunkType(_) => "unexpected chunk type",
                Error::UnknownChunkType(_) => "unknown chunk type",
                Error::NoJsonChunk => "no readable JSON chunk",
                Error::UnknownChunkEncoding { .. } => "unknown chunk encoding",
            }
        )
    }
}

impl ::std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_glb_header(length: u32) -> [u8; 12] {
        let mut buf = [0u8; 12];
        buf[..4].copy_from_slice(b"glTF");
        buf[4..8].copy_from_slice(&2u32.to_le_bytes());
        buf[8..12].copy_from_slice(&length.to_le_bytes());
        buf
    }

    /// A version 3 chunk: `uint32 chunkType, uint32 chunkEncoding, uint64
    /// chunkLength`, then the bytes, then padding to eight.
    fn chunk_v3(ty: [u8; 4], encoding: u32, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&ty);
        out.extend_from_slice(&encoding.to_le_bytes());
        out.extend_from_slice(&(body.len() as u64).to_le_bytes());
        out.extend_from_slice(body);
        while out.len() % 8 != 0 {
            out.push(0);
        }
        out
    }

    fn glb_v3(chunks: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = chunks.concat();
        let mut out = Vec::new();
        out.extend_from_slice(b"glTF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&((16 + body.len()) as u64).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn from_slice_rejects_length_below_header_size() {
        // GLB header that declares `length = 0`. The contents-length subtraction
        // (`length - 12`) must not underflow.
        let buf = make_glb_header(0);
        assert!(Glb::from_slice(&buf).is_err());
    }

    #[test]
    fn from_reader_rejects_length_below_header_size() {
        let buf = make_glb_header(0);
        assert!(Glb::from_reader(io::Cursor::new(buf)).is_err());
    }

    /// A version 3 container reads, with its reordered chunk header and its
    /// eight-byte alignment.
    #[test]
    fn a_version_3_container_reads() {
        // Five bytes, so the chunk needs three bytes of padding that
        // `chunkLength` does not count -- the case a reader gets wrong by
        // trusting the length to reach the next header.
        let json = br#"{"a":1}"#;
        let bin = b"abcde";
        let buf = glb_v3(&[
            chunk_v3(JSON, ENCODING_PLAIN, json),
            chunk_v3(BIN, ENCODING_PLAIN, bin),
        ]);
        let glb = Glb::from_slice(&buf).expect("a version 3 container reads");
        assert_eq!(glb.header.version, 3);
        assert_eq!(&glb.json[..], json);
        assert_eq!(glb.bin.as_deref(), Some(&bin[..]));
        assert_eq!(glb.chunks.len(), 2);
        // `buffer.chunk` indexes this, and a buffer that names nothing refers
        // to chunk 1.
        assert_eq!(glb.chunk(1).map(|c| c.ty), Some(BIN));
    }

    /// A non-JSON chunk may come first in version 3, and the first JSON chunk
    /// is still the main one.
    #[test]
    fn a_chunk_may_precede_the_json_in_version_3() {
        let json = br#"{"a":1}"#;
        let buf = glb_v3(&[
            chunk_v3(*b"XTRA", ENCODING_PLAIN, b"ignored"),
            chunk_v3(JSON, ENCODING_PLAIN, json),
            chunk_v3(JSON, ENCODING_PLAIN, br#"{"b":2}"#),
        ]);
        let glb = Glb::from_slice(&buf).expect("reads");
        assert_eq!(&glb.json[..], json, "the first JSON chunk is the main one");
        assert_eq!(glb.chunks.len(), 3);
    }

    /// Several BIN chunks, in any order, are all carried.
    #[test]
    fn version_3_carries_every_bin_chunk() {
        let buf = glb_v3(&[
            chunk_v3(JSON, ENCODING_PLAIN, br#"{}"#),
            chunk_v3(BIN, ENCODING_PLAIN, b"first"),
            chunk_v3(BIN, ENCODING_PLAIN, b"second"),
        ]);
        let glb = Glb::from_slice(&buf).expect("reads");
        assert_eq!(glb.bin.as_deref(), Some(&b"first"[..]));
        assert_eq!(glb.chunk(2).map(|c| &c.data[..]), Some(&b"second"[..]));
    }

    /// An encoding this crate does not know is refused, not guessed at.
    #[test]
    fn an_unknown_chunk_encoding_is_refused() {
        // On the main JSON chunk: the whole file goes, because nothing in it
        // can be read without it.
        let buf = glb_v3(&[chunk_v3(JSON, 7, br#"{"a":1}"#)]);
        assert!(
            Glb::from_slice(&buf).is_err(),
            "a main JSON chunk this crate cannot decode refuses the file"
        );

        // On a BIN chunk: the file still reads, and `bin` skips it rather
        // than handing back bytes that are not what they appear to be.
        let buf = glb_v3(&[
            chunk_v3(JSON, ENCODING_PLAIN, br#"{"a":1}"#),
            chunk_v3(BIN, 7, b"encoded"),
        ]);
        let glb = Glb::from_slice(&buf).expect("the JSON still reads");
        assert!(glb.bin.is_none(), "an encoded BIN chunk is not handed back");
        assert_eq!(glb.chunks.len(), 2, "but it is still carried");
    }

    /// A chunk length that no `usize` can hold is refused rather than cast.
    ///
    /// On a 32-bit target -- wasm among them -- this is any length above 4
    /// GiB, and a cast would wrap it to something small and plausible.
    #[test]
    fn a_chunk_longer_than_the_file_is_refused() {
        let mut chunk = Vec::new();
        chunk.extend_from_slice(&JSON);
        chunk.extend_from_slice(&ENCODING_PLAIN.to_le_bytes());
        chunk.extend_from_slice(&u64::MAX.to_le_bytes());
        chunk.extend_from_slice(br#"{"a":1}"#);
        let buf = glb_v3(&[chunk]);
        assert!(Glb::from_slice(&buf).is_err());
    }

    /// A declared file length with its high bit set is refused.
    #[test]
    fn a_length_with_its_high_bit_set_is_refused() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"glTF");
        buf.extend_from_slice(&3u32.to_le_bytes());
        buf.extend_from_slice(&(1u64 << 63).to_le_bytes());
        buf.extend_from_slice(&chunk_v3(JSON, ENCODING_PLAIN, br#"{}"#));
        assert!(Glb::from_slice(&buf).is_err());
    }

    /// A version 2 file still reads exactly as it did.
    #[test]
    fn a_version_2_container_still_reads() {
        let json = br#"{"a":1}"#;
        let mut buf = Vec::new();
        let mut body = Vec::new();
        // Version 2: `uint32 chunkLength, uint32 chunkType`, length including
        // the padding.
        let mut padded = json.to_vec();
        while padded.len() % 4 != 0 {
            padded.push(b' ');
        }
        body.extend_from_slice(&(padded.len() as u32).to_le_bytes());
        body.extend_from_slice(&JSON);
        body.extend_from_slice(&padded);
        buf.extend_from_slice(b"glTF");
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(&((12 + body.len()) as u32).to_le_bytes());
        buf.extend_from_slice(&body);

        let glb = Glb::from_slice(&buf).expect("a version 2 container reads");
        assert_eq!(glb.header.version, 2);
        assert_eq!(&glb.json[..], b"{\"a\":1} ", "padding is the chunk's own");
    }

    /// A round trip through the writer, which still emits version 2.
    #[test]
    fn writing_still_emits_version_2() {
        let glb = Glb {
            header: Header {
                magic: *b"glTF",
                version: 2,
                length: 0,
            },
            json: Cow::Borrowed(br#"{"a":1}"#),
            bin: Some(Cow::Borrowed(b"abcd")),
            chunks: Vec::new(),
        };
        let bytes = glb.to_vec().expect("written");
        assert_eq!(&bytes[4..8], &2u32.to_le_bytes(), "version 2 on the wire");
        let read = Glb::from_slice(&bytes).expect("read back");
        assert_eq!(&read.json[..], br#"{"a":1} "#);
        assert_eq!(read.bin.as_deref(), Some(&b"abcd"[..]));
    }
}
