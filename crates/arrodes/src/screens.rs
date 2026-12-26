//! The screens. Each is a view that puts components together, shows what the studio holds and calls it. [`desk`] opens and
//! closes their windows.

mod bar;
mod card;
mod desk;
mod done;
mod edit;
mod fly;
mod home;
mod library;
#[cfg(test)]
mod machine;
mod marks;
mod merge;
mod pick;
mod place;
mod preferences;
mod stack;
mod steps;
mod support;
#[cfg(test)]
mod tests;
mod thumbs;
mod wait;

pub use desk::Desk;
