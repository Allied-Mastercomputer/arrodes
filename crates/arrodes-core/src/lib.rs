//! The part of Arrodes that knows no operating system. It builds and is tested on every system.
//!
//! [`port`] names what a system has to provide; everything else here only computes, and asks through those traits.

pub mod area;
pub mod bitmap;
pub mod capability;
pub mod compose;
pub mod cue;
pub mod ease;
pub mod editor;
pub mod export;
pub mod gesture;
pub mod gifs;
pub mod health;
pub mod library;
pub mod log;
pub mod markup;
pub mod pace;
pub mod paint;
pub mod part;
pub mod port;
pub mod queue;
pub mod repository;
pub mod reshape;
pub mod session;
pub mod settings;
pub mod sound;
pub mod steps;
pub mod turns;
pub mod typed;
