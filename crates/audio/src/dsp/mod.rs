//! Signal processing building blocks. Everything works on fixed quanta of [`Q`] frames so that results never depend on the
//! caller's block size, allocates only at construction, and is free of denormals and zipper noise.
pub mod biquad;
pub mod block;
pub mod declip;
pub mod delay;
pub mod dynamics;
pub mod eq;
pub mod fft;
pub mod limiter;
pub mod math;
pub mod oversample;
pub mod resample;
pub mod strictpeak;
pub mod truepeak;
pub mod wsola;

pub use block::{Block, CH, Q};
