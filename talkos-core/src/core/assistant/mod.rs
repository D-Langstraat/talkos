//! The assistant: one brain behind every way of talking to TalkOS.

mod abilities;
mod about;
pub mod brain;
pub mod chats;
mod conversation;
pub mod diagnose;
pub mod engine;
pub mod everyday;
pub mod explain;
pub mod facts;
pub mod gate;
pub mod get_model;
mod icons;
pub mod intent;
pub mod learned;
pub mod look;
mod machine;
pub mod make;
pub mod matches;
pub mod old_chats;
mod place;
pub mod recipes;
pub mod reply;
pub mod schedule;
pub mod self_repair;
pub mod setups;
pub mod speech;
pub mod teach;
pub mod understand;
pub mod voice;
pub mod windows;
mod work;

pub use engine::{Assistant, Parts, Session, Status};
pub use reply::{Choice, Progress, Reply};
