#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod benchmark;
mod canvas;
mod commands;
mod export;
mod model;
mod platform;
mod render;
mod showcase;
mod storage;
fn main() -> windows::core::Result<()> {
    platform::run().inspect_err(|e| {
        eprintln!(
            "MindForge startup/message loop: {:?} {}",
            e.code(),
            e.message()
        )
    })
}
