//! OpenTimelineIO JSON. The standard schemas carry cuts, gaps, dissolves, constant speed, markers and nesting for every reader; everything else
//! travels in `metadata.pounce`, the place the format reserves for it, so that Pounce reads back exactly what it wrote. When another application
//! has changed the timeline in between, its structure wins and the metadata follows.
mod others;
mod read;
mod resolve;
mod time;
mod write;
pub(crate) use read::read;
pub(crate) use write::write;

/// Key of our namespace in every metadata dictionary.
const NS: &str = "pounce";
