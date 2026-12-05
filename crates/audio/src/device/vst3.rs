//! VST 3 plug-ins, in the helper process of their own (`crate::vst3`): their modules, classes, instances and editors. The interfaces are
//! those of the VST 3 SDK (MIT); nothing of the SDK's code is linked.
mod com;
mod host;
pub mod plug;
pub mod view;

pub use host::Edit;
pub use plug::{AUDIO_MODULE, ClassEntry, Module, Plugin};
