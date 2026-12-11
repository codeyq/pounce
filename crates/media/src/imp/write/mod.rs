//! Movie and WAV writing.
pub mod animation;
pub mod audio_enc;
pub mod closed;
mod still;
pub mod encoder;
pub mod held;
pub mod mux;
pub mod dcp;
pub mod imf;
pub mod live;
pub mod mxf;
pub mod package;
pub mod parallel;
pub mod passes;
pub mod patch;
pub mod soft_enc;
#[cfg(test)]
mod tests;
pub mod sound;
pub mod tags;
pub mod text;
pub mod through;
pub mod twice;
pub mod wav;
pub mod writer;
