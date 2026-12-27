//! Lane core-control: speakers, rooms, groups, playback, volume, sound and sources.
//! Every command in a module is a free function that `define_controller!` calls.

pub mod art;
pub mod bonding;
pub mod device;
pub mod groups;
pub mod playback;
pub mod sound;
pub mod sources;
pub mod system;
pub mod volume;
