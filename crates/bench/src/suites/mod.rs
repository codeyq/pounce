//! All benchmarks, grouped by what they stand for. Every promise of the product appears here, measurable or not.
use crate::harness::Suite;

#[cfg(feature = "audio")]
mod audio;
mod base;
#[cfg(feature = "engine")]
mod cache;
#[cfg(feature = "color")]
mod color;
#[cfg(feature = "commands")]
mod command;
#[cfg(feature = "commands")]
mod film;
#[cfg(feature = "render")]
mod fx;
#[cfg(feature = "render")]
mod gpu;
#[cfg(feature = "mcp")]
mod mcp;
#[cfg(feature = "render")]
mod media;
#[cfg(feature = "model")]
mod model;
#[cfg(feature = "views")]
mod hand;
#[cfg(feature = "views")]
mod pages;
#[cfg(feature = "render")]
mod plan;
#[cfg(feature = "engine")]
mod first;
#[cfg(feature = "engine")]
mod multiview;
#[cfg(feature = "commands")]
mod photo;
#[cfg(feature = "engine")]
mod play;
mod system;
#[cfg(feature = "ui")]
mod ui;

pub fn all() -> Suite {
    let mut s = Suite::default();
    base::add(&mut s);
    #[cfg(feature = "color")]
    color::add(&mut s);
    #[cfg(feature = "model")]
    model::add(&mut s);
    #[cfg(feature = "render")]
    {
        plan::add(&mut s);
        gpu::add(&mut s);
        fx::add(&mut s);
        media::add(&mut s);
    }
    #[cfg(feature = "audio")]
    audio::add(&mut s);
    #[cfg(feature = "engine")]
    {
        play::add(&mut s);
        cache::add(&mut s);
        multiview::add(&mut s);
        first::add(&mut s);
    }
    #[cfg(feature = "commands")]
    {
        command::add(&mut s);
        film::add(&mut s);
        photo::add(&mut s);
    }
    #[cfg(feature = "mcp")]
    mcp::add(&mut s);
    #[cfg(feature = "ui")]
    ui::add(&mut s);
    #[cfg(feature = "views")]
    {
        pages::add(&mut s);
        hand::add(&mut s);
    }
    system::add(&mut s);
    s
}
