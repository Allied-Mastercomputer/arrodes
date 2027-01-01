//! The part of Arrodes that knows no operating system. It builds and is tested on every system.
//!
//! [`port`] names what a system has to provide; everything else here only computes, and asks through those traits.

pub mod area;
pub mod bitmap;
pub mod camera;
pub mod capability;
pub mod cue;
pub mod drawing;
pub mod ease;
pub mod export;
pub mod gesture;
pub mod gifs;
pub mod health;
pub mod library;
pub mod log;
pub mod pace;
pub mod paint;
pub mod part;
pub mod pieces;
pub mod port;
pub mod project;
pub mod queue;
pub mod repository;
pub mod reshape;
pub mod ring;
pub mod session;
pub mod settings;
pub mod sound;
pub mod sprite;
pub mod steps;
pub mod stretch;
pub mod timeline;
pub mod turns;
pub mod typed;
