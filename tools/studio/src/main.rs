#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("Zenith Studio requires Windows OpenGL.");
    std::process::exit(1);
}

#[cfg(windows)]
mod anim_panel;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod cli;
#[cfg(windows)]
mod diagnostics;
#[cfg(windows)]
mod document;
#[cfg(windows)]
mod editor;
#[cfg(windows)]
mod export_presets;
#[cfg(windows)]
mod git;
#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod input_panel;
#[cfg(windows)]
mod lsp_client;
#[cfg(windows)]
mod menu;
#[cfg(windows)]
mod palette;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod profiler_panel;
#[cfg(windows)]
mod project;
#[cfg(windows)]
mod recovery;
#[cfg(windows)]
mod script_props;
#[cfg(windows)]
mod run_profile;
#[cfg(windows)]
mod scene_inspector;
#[cfg(windows)]
mod scene_panel;
#[cfg(windows)]
mod scene_viewport;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod settings;
#[cfg(windows)]
mod terminal;
#[cfg(windows)]
mod theme;
#[cfg(windows)]
mod ui_panel;
#[cfg(windows)]
mod watcher;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
mod workspace_dialog;

#[cfg(windows)]
fn main() {
    if let Err(error) = app::run() {
        win32::alert(&error.to_string());
        std::process::exit(1);
    }
}
