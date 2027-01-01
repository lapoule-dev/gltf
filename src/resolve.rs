// Resolving a document's payload from bytes the caller already holds.

use crate::{binary, buffer, image, Document, Error, Result};
use std::borrow::Cow;

/// The bytes of chunk `index`, refused when it is absent or encoded.
///
/// A version 2 container is parsed into chunks too, so chunk 1 is its `BIN`
/// chunk and this is the same answer `blob` would have given.
pub(crate) fn chunk_bytes(chunks: &[binary::Chunk<'_>], index: usize) -> Result<Vec<u8>> {
    let chunk = chunks.get(index).ok_or(Error::MissingChunk(index))?;
    if !chunk.is_plain() {
        // Not `MissingChunk`: the chunk is right there, and what is wrong with
        // it is its encoding. An asset may carry an encoded chunk that nothing
        // references and still be perfectly readable, so the two cases are
        // told apart rather than folded into "no such chunk".
        return Err(Error::Binary(binary::Error::UnknownChunkEncoding {
            ty: chunk.ty,
            encoding: chunk.encoding,
        }));
    }
    Ok(chunk.data.to_vec())
}

/// The bytes of chunk `index` without copying them.
///
/// Same refusals as [`chunk_bytes`], which is this plus a copy.
fn chunk_slice<'a>(chunks: &'a [binary::Chunk<'a>], index: usize) -> Result<&'a [u8]> {
    let chunk = chunks.get(index).ok_or(Error::MissingChunk(index))?;
    if !chunk.is_plain() {
        return Err(Error::Binary(binary::Error::UnknownChunkEncoding {
            ty: chunk.ty,
            encoding: chunk.encoding,
        }));
    }
    Ok(chunk.data.as_ref())
}

/// Brings a buffer's bytes up to what the document says they are.
///
/// Padding to four bytes is what the specification allows a producer to leave
/// off the end; a buffer shorter than its own `byteLength` after that is a
/// buffer the accessors would read past.
///
/// Borrowed bytes stay borrowed unless the padding is actually needed, which
/// for a buffer that came from a container chunk it never is: the container
/// aligns its chunks to four already. That is the whole of the saving -- a
/// large tile's `BIN` chunk is megabytes, and copying it was the most
/// expensive thing resolving a buffer did.
fn finish<'a>(data: Cow<'a, [u8]>, buffer: &buffer::Buffer<'_>) -> Result<Cow<'a, [u8]>> {
    let short = |len: usize| {
        Err(Error::BufferLength {
            buffer: buffer.index(),
            expected: buffer.length(),
            actual: len,
        })
    };
    if data.len() % 4 == 0 {
        return if data.len() < buffer.length() {
            short(data.len())
        } else {
            Ok(data)
        };
    }
    let mut data = data.into_owned();
    while data.len() % 4 != 0 {
        data.push(0);
    }
    if data.len() < buffer.length() {
        return short(data.len());
    }
    Ok(Cow::Owned(data))
}

/// Every URI this document's buffers name, in buffer order.
///
/// A caller that must fetch before it can decode asks this first. The URIs are
/// as the document wrote them: relative to the document, not resolved, and not
/// unescaped -- resolving them is the caller's, because only the caller knows
/// what the document was fetched from.
pub fn buffer_uris<'a>(document: &'a Document) -> impl Iterator<Item = (usize, &'a str)> + 'a {
    document.buffers().filter_map(|b| match b.source() {
        buffer::Source::Uri(uri) => Some((b.index(), uri)),
        buffer::Source::Bin | buffer::Source::Chunk(_) => None,
    })
}

/// Every URI this document's images name, in image order.
///
/// As [`buffer_uris`], for images. An image stored in a buffer view names no
/// URI and is not listed.
pub fn image_uris<'a>(document: &'a Document) -> impl Iterator<Item = (usize, &'a str)> + 'a {
    document.images().filter_map(|i| match i.source() {
        image::Source::Uri { uri, .. } => Some((i.index(), uri)),
        image::Source::View { .. } => None,
    })
}

/// Resolves every buffer of a document, doing no I/O of its own.
///
/// This is the reading path for a host that fetches for itself: a browser, a
/// tile streamer, anything whose files do not come from a filesystem and whose
/// decode must not block. The container's chunks answer the buffers that name
/// one, and `fetched` answers the buffers that name a URI -- with bytes the
/// caller has already read, by whatever means, including a `data:` URI the
/// caller decoded itself.
///
/// `fetched` is called once per URI buffer, in buffer order, and never for a
/// buffer the chunks answer. Answering `None` is an error naming that buffer:
/// a buffer is not optional, and a document whose geometry is half there is
/// not a document to draw.
///
/// The padding and length rules are the importer's own, so a buffer resolved
/// here and one resolved from a filesystem hold the same bytes.
pub fn buffers<'a, F>(
    document: &Document,
    chunks: &'a [binary::Chunk<'a>],
    mut fetched: F,
) -> Result<Vec<Cow<'a, [u8]>>>
where
    F: FnMut(&str) -> Option<Vec<u8>>,
{
    let mut buffers = Vec::new();
    for buffer in document.buffers() {
        let data: Cow<'a, [u8]> = match buffer.source() {
            buffer::Source::Uri(uri) => {
                Cow::Owned(fetched(uri).ok_or(Error::MissingExternalBuffer(buffer.index()))?)
            }
            // A buffer that names no chunk refers to chunk 1.
            buffer::Source::Bin => Cow::Borrowed(chunk_slice(chunks, 1)?),
            buffer::Source::Chunk(index) => Cow::Borrowed(chunk_slice(chunks, index)?),
        };
        buffers.push(finish(data, &buffer)?);
    }
    Ok(buffers)
}
