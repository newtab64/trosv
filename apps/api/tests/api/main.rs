//! Calls the real API over a copy of the demo database.
#![expect(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    reason = "a panic is how a test fails"
)]

mod ai;
mod auth;
mod common;
mod listing;
mod messaging;
