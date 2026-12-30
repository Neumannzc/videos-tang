#![recursion_limit = "512"]
mod agent;
mod analysis;
mod assignment;
mod audio;
mod batch;
mod catalog;
mod clocked;
mod common;
mod composite;
mod delivery;
mod direct;
mod exchange;
mod graphics;
mod inference;
mod kdenlive;
mod local_models;
mod maintenance;
mod media;
mod planning;
mod previews;
mod process;
mod projects;
mod quality;
mod quickcut;
mod render;
mod review;
mod runtime;
mod server;
mod snapshot;
mod storage;
mod studio;
mod task;
mod transcript;
mod upgrade;
mod vault;
mod viewer;
mod workflow;
fn main() {
    if let Err(e) = server::run() {
        eprintln!("{e:#}");
        std::process::exit(1)
    }
}
