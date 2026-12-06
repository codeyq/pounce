//! Picture files in 100 % safe Rust, where the system's own readers and writers do not do: Photoshop layers, whether TIFF-like files are whole, what cameras store beside their RAW data, OpenEXR,
//! animated GIF, PNG and WebP. Hostile files cannot panic, hang or take more memory than their pictures need.
#![forbid(unsafe_code)]
pub mod apng;
pub mod exr;
pub mod exr_write;
pub mod gif;
pub mod lottie;
pub mod palette;
pub mod psd;
pub mod stored;
pub mod tiff;
pub mod tiff_pack;
pub mod timing;
pub mod webp;
