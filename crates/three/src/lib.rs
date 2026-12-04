//! Things in space: meshes and what rays find in them, bodies made of outlines, the mathematics of materials and cameras, and the files of others that hold
//! such things. No graphics processor here: `pn-render` draws what is made. Files are of strangers: nothing here trusts a number of one.
//!
//! Space is that of the picture: px of a 1080-line frame from its middle, x right, y down, z away. That is right-handed; what comes from files with y up and z
//! towards whoever looks is turned half around x.
#![forbid(unsafe_code)]
pub mod brdf;
pub mod math;
pub mod mesh;
pub mod outline;
pub mod read;
pub mod solid;
pub mod solve;

pub use math::{Camera, M34, V};
pub use mesh::{Mesh, Soup};
