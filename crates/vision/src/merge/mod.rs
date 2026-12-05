//! One photograph of many: exposures become one with all the light (`stack`), a burst becomes one with less noise (the same), neighbours become a panorama
//! (`pano`), pictures that are sharp in different places become one that is sharp everywhere (`focus`).
//!
//! All of it is done in linear light. The result is light again and is developed like a photograph that a camera took.
pub mod focus;
pub mod kind;
pub mod pano;
pub mod place;
pub mod stack;
