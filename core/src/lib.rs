//! The mixer without its window: values, files, USB, the local page.
pub mod actions;
pub mod app_block;
pub mod autosave;
pub mod connection;
pub mod device;
pub mod engine;
pub mod files;
pub mod log;
pub mod protocol;
pub mod settings;
pub mod state;
pub mod web;
pub mod win;
pub mod workspace;
pub mod world;

#[cfg(test)]
mod tests;
