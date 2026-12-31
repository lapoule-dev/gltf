//! # Basic usage
//!
//! Visiting the accessors of a glTF asset.
//!
//! ```
//! # fn run() -> Result<(), Box<dyn std::error::Error>> {
//! # let gltf = gltf::Gltf::open("examples/Box.gltf")?;
//! for accessor in gltf.accessors() {
//!     println!("Accessor #{}", accessor.index());
//!     println!("offset: {:?}", accessor.offset());
//!     println!("count: {}", accessor.count());
//!     println!("data_type: {:?}", accessor.data_type());
//!     println!("dimensions: {:?}", accessor.dimensions());
//! }
//! # Ok(())
//! # }
//! # fn main() {
//! #    let _ = run().expect("runtime error");
//! # }
//! ```
//!
//! # Utility functions
//!
//! Reading the values from the `vec3` accessors of a glTF asset.
//!
//! ## Note
//!
//! The [`Iter`] utility is a low-level iterator intended for use in special
//! cases. The average user is expected to use reader abstractions such as
//! [`mesh::Reader`].
//!
//! [`Iter`]: struct.Iter.html
//! [`mesh::Reader`]: ../mesh/struct.Reader.html
//!
//! ```
//! # fn run() -> Result<(), Box<dyn std::error::Error>> {
//! # use gltf::accessor::{DataType, Dimensions, Iter};
//! let (gltf, buffers, _) = gltf::import("examples/Box.gltf")?;
//! let get_buffer_data = |buffer: gltf::Buffer| buffers.get(buffer.index()).map(|x| &*x.0);
//! for accessor in gltf.accessors() {
//!     match (accessor.data_type(), accessor.dimensions()) {
//!         (DataType::F32, Dimensions::Vec3) => {
//!             if let Some(iter) = Iter::<[f32; 3]>::new(accessor, get_buffer_data) {
//!                 for item in iter {
//!                     println!("{:?}", item);
//!                 }
//!             }
//!         }
//!         _ => {},
//!     }
//! }
//! # Ok(())
//! # }
//! # fn main() {
//! #    let _ = run().expect("runtime error");
//! # }
//! ```

use crate::{buffer, Document};

pub use json::accessor::ComponentType as DataType;
pub use json::accessor::Type as Dimensions;
#[cfg(feature = "extensions")]
use serde_json::{Map, Value};

/// Utility functions.
#[cfg(feature = "utils")]
#[cfg_attr(docsrs, doc(cfg(feature = "utils")))]
pub mod util;

/// Reading a vertex attribute as `f32` whatever component type holds it.
#[cfg(feature = "utils")]
#[cfg_attr(docsrs, doc(cfg(feature = "utils")))]
pub mod dequantize;

/// Contains data structures for sparse storage.
pub mod sparse;

#[cfg(feature = "utils")]
#[doc(inline)]
pub use self::util::{Item, Iter};

/// A typed view into a buffer view.
#[derive(Clone, Debug)]
pub struct Accessor<'a> {
    /// The parent `Document` struct.
    document: &'a Document,

    /// The corresponding JSON index.
    index: usize,

    /// The corresponding JSON struct.
    json: &'a json::accessor::Accessor,
}

impl<'a> Accessor<'a> {
    /// Constructs an `Accessor`.
    pub(crate) fn new(
        document: &'a Document,
        index: usize,
        json: &'a json::accessor::Accessor,
    ) -> Self {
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

    /// Returns the size of each component that this accessor describes.
    ///
    /// # Panics
    ///
    /// Panics when the accessor's component type is one this crate does not
    /// know, which glTF 2.1 permits ("Custom Component Type"). Prefer
    /// [`Accessor::try_size`], which reports that case instead.
    pub fn size(&self) -> usize {
        self.data_type().size() * self.dimensions().multiplicity()
    }

    /// The size of each component, or `None` for a component type or
    /// dimensionality this crate does not know.
    ///
    /// Unlike [`Accessor::size`] this never panics, so it is safe on a
    /// document read without validation.
    pub fn try_size(&self) -> Option<usize> {
        Some(self.component_type()?.size() * self.try_dimensions()?.multiplicity())
    }

    /// Returns the buffer view this accessor reads from.
    ///
    /// This may be `None` if the corresponding accessor is sparse.
    pub fn view(&self) -> Option<buffer::View<'a>> {
        self.json
            .buffer_view
            .map(|view| self.document.views().nth(view.value()).unwrap())
    }

    /// Returns the offset relative to the start of the parent buffer view in bytes.
    ///
    /// This will be 0 if the corresponding accessor is sparse.
    pub fn offset(&self) -> usize {
        // TODO: Change this function to return Option<usize> in the next
        // version and return None for sparse accessors.
        self.json.byte_offset.unwrap_or_default().0 as usize
    }

    /// Returns the number of components within the buffer view - not to be confused
    /// with the number of bytes in the buffer view.
    pub fn count(&self) -> usize {
        self.json.count.0 as usize
    }

    /// Returns the data type of components in the attribute.
    ///
    /// # Panics
    ///
    /// Panics when the component type is one this crate does not know. glTF
    /// 2.1 explicitly allows a "Custom Component Type", and a document read
    /// with [`Gltf::from_slice_without_validation`](crate::Gltf::from_slice_without_validation)
    /// is never checked, so prefer [`Accessor::component_type`].
    pub fn data_type(&self) -> DataType {
        self.json.component_type.unwrap().0
    }

    /// The data type of the components, or `None` when it is one this crate
    /// does not know.
    ///
    /// Unlike [`Accessor::data_type`] this never panics.
    pub fn component_type(&self) -> Option<DataType> {
        match self.json.component_type {
            json::validation::Checked::Valid(ty) => Some(ty.0),
            json::validation::Checked::Invalid => None,
        }
    }

    /// The dimensionality of the elements, or `None` when it is one this
    /// crate does not know (glTF 2.1 allows a "Custom Element Type").
    ///
    /// Unlike [`Accessor::dimensions`] this never panics.
    pub fn try_dimensions(&self) -> Option<Dimensions> {
        match self.json.type_ {
            json::validation::Checked::Valid(ty) => Some(ty),
            json::validation::Checked::Invalid => None,
        }
    }

    /// Whether the integer components are normalized before use.
    ///
    /// Always `false` for a component type that may not be normalized, so a
    /// reader may trust it without re-checking the type.
    pub fn is_normalized(&self) -> bool {
        self.json.normalized
            && self
                .component_type()
                .is_some_and(DataType::may_be_normalized)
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

    /// Specifies if the attribute is a scalar, vector, or matrix.
    pub fn dimensions(&self) -> Dimensions {
        self.json.type_.unwrap()
    }

    /// Returns the minimum value of each component in this attribute.
    pub fn min(&self) -> Option<json::Value> {
        self.json.min.clone()
    }

    /// Returns the maximum value of each component in this attribute.
    pub fn max(&self) -> Option<json::Value> {
        self.json.max.clone()
    }

    /// Optional user-defined name for this object.
    #[cfg(feature = "names")]
    #[cfg_attr(docsrs, doc(cfg(feature = "names")))]
    pub fn name(&self) -> Option<&'a str> {
        self.json.name.as_deref()
    }

    /// Specifies whether integer data values should be normalized.
    pub fn normalized(&self) -> bool {
        self.json.normalized
    }

    /// Returns sparse storage of attributes that deviate from their initialization
    /// value.
    pub fn sparse(&self) -> Option<sparse::Sparse<'a>> {
        self.json
            .sparse
            .as_ref()
            .map(|json| sparse::Sparse::new(self.document, json))
    }
}
