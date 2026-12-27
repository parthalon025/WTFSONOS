//! Tells Tauri which commands exist and which windows may call them. Without this list, every
//! window may call every command.

use std::{env, fs, path::Path};

// Holds only the two tables, so the build script does not have to compile the core.
#[path = "../crates/core/src/commands.rs"]
mod commands;

macro_rules! speakers {
    ($($area:ident :: $module:ident {
        $($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
    })*) => { const SPEAKERS: &[&str] = &[$($(stringify!($name),)*)*]; };
}
macro_rules! app {
    ($($module:ident {
        $($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
    })*) => { const APP: &[&str] = &[$($(stringify!($name),)*)*]; };
}
crate::with_speaker_commands!(speakers);
crate::with_app_commands!(app);

/// The mini player shows one group, so it gets playback, volume and little else.
const MINI: &[&str] = &[
    "get_settings",
    "get_cached_system",
    "get_system",
    "play",
    "pause",
    "stop",
    "next_track",
    "previous_track",
    "set_room_volume",
    "adjust_room_volume",
    "set_room_mute",
    "begin_group_volume",
    "set_group_volume",
    "adjust_group_volume",
    "set_group_mute",
    "show_window",
    "hide_window",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../crates/core/src/commands.rs");

    let all = [SPEAKERS, APP].concat();
    for name in MINI {
        assert!(all.contains(name), "the mini player is allowed {name}, which is not a command");
    }
    let permission = |identifier: &str, commands: &[&str]| {
        format!("[[permission]]\nidentifier = \"{identifier}\"\ncommands.allow = {commands:?}\n\n")
    };
    let folder = Path::new(&env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("windows");
    fs::create_dir_all(&folder).expect("the build folder is writable");
    fs::write(
        folder.join("commands.toml"),
        permission("every-command", &all) + &permission("mini-player-commands", MINI),
    )
    .expect("the build folder is writable");

    let pattern = folder.join("*.toml").to_string_lossy().into_owned();
    let manifest = tauri_build::AppManifest::new().permissions_path_pattern(pattern.leak());
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("the Tauri configuration is valid");
}
