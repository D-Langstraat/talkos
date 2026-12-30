// ============================================================================
// File: talkos-overlay/src/by_tab.rs
// Module: By Tab (buttons without a mouse)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Lets every button be reached without a mouse.
//
// Tab goes from the line to type in to the next thing that can be pressed, in
// the order in which the window is read, and round again to the line. Shift
// and Tab go the other way.
//
//   - Nothing here knows one button from another: the window that was really
//     drawn is gone through, the way a screen reader does (see aloud.rs).
//   - A button is known by what it does. The window is made anew for every
//     picture, so there is no button that stays and could be remembered.
// ============================================================================

use std::cell::RefCell;

use iced::advanced::{renderer, Renderer as _};
use iced::{border, Color, Rectangle, Renderer};

use crate::aloud::Piece;
use crate::{look, Message};

/// Room above and below a button that was out of sight.
const ROOM: f32 = 12.0;

/// The button that the keys are on.
#[derive(Debug, Clone)]
pub struct Stop {
    pub does: Message,
    /// Which of all the pieces of the window it was.
    at: usize,
    /// How far the talk has to move for it to be seen.
    pub out_of_sight: f32,
}

thread_local! {
    /// The button that the keys are on, known by what it does. It stands here
    /// so that each button can ask while it is made (see `is_here`).
    static HERE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Returns the text that a button is known by.
fn known_by(does: &Message) -> String {
    format!("{does:?}")
}

/// Sets which button the keys are on. None means the line to type in.
pub fn keys_are_on(stop: Option<&Stop>) {
    HERE.set(stop.map(|stop| known_by(&stop.does)));
}

/// Whether the keys are on the button that does this.
pub fn is_here(does: &Message) -> bool {
    HERE.with_borrow(|here| here.as_ref().is_some_and(|here| *here == known_by(does)))
}

/// Draws the line around the button at `bounds` that the keys are on.
pub fn draw_the_line(renderer: &mut Renderer, bounds: Rectangle) {
    let line = renderer::Quad {
        bounds,
        border: border::rounded(8).width(2).color(look::accent()),
        ..renderer::Quad::default()
    };
    renderer.fill_quad(line, Color::TRANSPARENT);
}

/// Finds that button again in the window as it is now. None when it is gone.
///
/// If several do the same, it is the one nearest to where it was.
pub fn still_there(pieces: &[Piece], stop: &Stop) -> Option<Stop> {
    let same = known_by(&stop.does);
    let all = stops(pieces);
    let same = all.filter(|(_, does)| known_by(does) == same);
    let nearest = same.min_by_key(|(at, _)| at.abs_diff(stop.at));
    nearest.map(|(at, does)| there(pieces, at, does))
}

/// Returns the button that Tab goes to next, or None for the line to type in.
///
/// `now` is where the keys are, and `back` is true with Shift.
pub fn next(pieces: &[Piece], now: Option<&Stop>, back: bool) -> Option<Stop> {
    let line = pieces.iter().position(Piece::is_typed_in).unwrap_or(0);
    let mut all: Vec<(usize, Option<&Message>)> =
        stops(pieces).map(|(at, does)| (at, Some(does))).collect();
    // The line to type in stands in the round like a button that does nothing.
    all.push((line, None));
    all.sort_by_key(|(at, _)| *at);
    let from = match now {
        None => line,
        // One that went away leaves its place behind.
        Some(stop) => still_there(pieces, stop).map_or(line, |stop| stop.at),
    };
    let is_now = |(at, does): &(usize, Option<&Message>)| {
        *at == from && (now.is_none() || from == line || does.is_some())
    };
    let place = all.iter().position(is_now)?;
    // One step back is the same as all but one forward. That way nothing goes
    // below zero.
    let step = if back { all.len() - 1 } else { 1 };
    let (at, does) = all[(place + step) % all.len()];
    does.map(|does| there(pieces, at, does))
}

/// Everything that can be pressed in the window that has the line to type in,
/// with its place among all pieces.
fn stops(pieces: &[Piece]) -> impl Iterator<Item = (usize, &Message)> {
    let window = pieces.iter().find(|piece| piece.is_typed_in());
    let window = window.map(Piece::window);
    pieces
        .iter()
        .enumerate()
        .filter(move |(_, piece)| window.is_none_or(|window| piece.window() == window))
        .filter_map(|(at, piece)| piece.stop().map(|(does, _)| (at, does)))
}

/// Returns the button at place `at`, with how far the talk has to move to show
/// it: less than zero is up, more is down.
fn there(pieces: &[Piece], at: usize, does: &Message) -> Stop {
    let piece = &pieces[at];
    let bounds = piece.stop().map(|(_, bounds)| bounds).unwrap_or_default();
    let out_of_sight = piece.moves_in().map_or(0.0, |seen| {
        let above = bounds.y - ROOM - seen.y;
        let below = bounds.y + bounds.height + ROOM - (seen.y + seen.height);
        match (above < 0.0, below > 0.0) {
            (true, _) => above,
            (false, true) => below,
            _ => 0.0,
        }
    });
    Stop {
        does: does.clone(),
        at,
        out_of_sight,
    }
}

// END OF FILE
