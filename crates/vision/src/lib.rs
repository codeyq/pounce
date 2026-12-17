//! Computer vision for Pounce: tracking, stabilization, people and masks, smart reframe, search, quality and color statistics.
//!
//! Everything here *measures*. Results are plain, serializable values (tracks, keyframes, paths, masks, scores); applying them to a project is the job
//! of the commands that call this crate. Nothing needs a permission prompt, nothing leaves the machine.
//!
//! | Task | Entry points |
//! |---|---|
//! | Frames of a clip | [`frames::read`], [`frames::grab`] |
//! | Track a window region / points / a box | [`cloud::track_region`], [`cloud::track_points`], [`object::track_box`]; interactive: [`cloud::CloudTracker`] |
//! | Track -> keyframes | [`track::PlaneTrack::window_keys`], [`keys::clip_frames`] |
//! | Camera motion, stabilization | [`camera::analyze`], [`stabilize::analyze`], [`stabilize::Stabilization::transform`] |
//! | Camera motion as a recording says it | [`gyro::read`], [`gyro::measure`] |
//! | Faces, people | [`faces::analyze`], [`faces::group`], [`faces::find`] |
//! | Masks | [`mask::segment`], [`mask::MaskTrack::texture`] |
//! | How near everything is, guessed | [`depth::guess`] |
//! | Where the sky is | [`sky::mask`] |
//! | A surface that bends | [`surface::track`] |
//! | Points of faces | [`landmarks::analyze`] |
//! | A photograph without its noise | [`clean::clean`] |
//! | Film without its noise | [`film_noise::clean`] |
//! | Detail of soft pictures | [`detail::sharper`] |
//! | Networks, own and given | [`nets::get`], [`nets::install`] |
//! | One photograph of many | [`merge::stack`] |
//! | Reframe to another aspect | [`reframe::sight`], [`reframe::ReframePath::plan`], [`reframe::ReframePath::keys`] |
//! | What a reframing holds | [`framed::held`], [`framed::only`] |
//! | Similar pictures, duplicates, labels | [`search::index`], [`search::find`], [`search::duplicates`] |
//! | Text on screen, slates | [`text::read_screen`], [`text::find_slate`] |
//! | Quality, best frames | [`quality::analyze`], [`quality::shots`], [`quality::best_frames`] |
//! | Shot size, camera moves | [`shot::shot_size`], [`shot::camera_moves`] |
//! | Colors | [`palette::dominant`], [`stats::StatsBuilder`] |
//!
//! # Conventions
//! * Positions are normalized to the upright, display-oriented picture: (0, 0) top left, (1, 1) bottom right. "Centered" coordinates (camera motion,
//!   stabilization) have their origin in the middle, the picture height as unit and y pointing down.
//! * Pixel coordinates are continuous; the center of the first pixel is (0.5, 0.5).
//! * Frames are source frame numbers (`VideoFrame::index`). Rotations are in radians, clockwise on screen, unless a name says degrees.
//! * Long jobs take a [`frames::Ctl`] (progress, cancellation) and decode ahead in the background.
//! * Same input, same result: every random choice is seeded, sums are ordered, the number of threads does not matter. Vision requests are the
//!   exception; their results depend on the operating system.
//! * `unsafe` exists only in [`apple`], the Vision bindings.
#![deny(unsafe_code)]

pub mod alike;
pub mod apple;
pub mod busy;
pub mod camera;
pub mod clap;
pub mod clean;
pub mod cloud;
pub mod defects;
pub mod depth;
pub mod detail;
pub mod dolly;
pub mod enlarge;
pub mod faces;
pub mod face_age;
pub mod style;
pub mod features;
mod fit;
pub mod framed;
pub mod frames;
pub mod geom;
pub mod gyro;
pub mod heal;
pub mod image;
pub mod keys;
pub mod film_noise;
pub mod fringes;
pub mod lens;
pub mod lips;
mod klt;
pub mod land;
pub mod landmarks;
pub mod mask;
pub mod merge;
pub mod nets;
pub mod forms;
mod net;
pub mod object;
pub mod palette;
pub mod perforations;
pub mod screens;
mod path;
pub mod point;
pub mod points;
pub mod portrait;
pub mod quality;
pub mod reframe;
mod register;
pub mod search;
pub mod small;
pub mod shot;
pub mod sky;
pub mod stabilize;
pub mod stats;
pub mod stereo;
pub mod surface;
#[doc(hidden)]
pub mod synth;
pub mod text;
pub mod track;
pub mod unet;
pub mod words;
pub mod writing;
