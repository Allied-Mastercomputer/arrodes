//! The screens. Each is a view that puts components together, shows what the studio holds and calls it. [`desk`] opens and
//! closes their windows.

mod applive;
mod ask;
mod bar;
mod camera;
mod card;
mod choose;
mod desk;
mod done;
mod draw;
mod edge;
mod editor;
mod face;
mod file_side;
mod files;
mod fly;
mod halo;
mod home;
mod ink;
mod keys;
mod lesson;
mod library;
mod live;
#[cfg(test)]
mod machine;
mod moments;
mod pick;
mod pin;
mod place;
mod play;
mod preferences;
mod ring;
mod say;
mod shape;
mod shortcuts;
mod stack;
mod steps;
mod support;
#[cfg(test)]
mod tests;
mod thumbs;
mod tools;
mod trial;
mod wait;
mod welcome;

pub use desk::Desk;
