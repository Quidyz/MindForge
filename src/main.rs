mod canvas;
mod commands;
mod model;
mod platform;
mod render;
fn main() -> windows::core::Result<()> {
    platform::run().inspect_err(|e| {
        eprintln!(
            "MindForge startup/message loop: {:?} {}",
            e.code(),
            e.message()
        )
    })
}
