//! Finding things in the user's files.
//!
//! [`find`] looks at names only, live, and stores nothing, so it works
//! everywhere without setup. [`index`] looks inside files, and only in the
//! folders the user has asked TalkOS to read.

pub mod find;
pub mod index;
pub mod media;
pub mod tags;
