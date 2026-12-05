mod app;
mod config;
mod modules;
mod routes;
mod shared;
pub mod testing;

#[path = "../database/seeders/mod.rs"]
pub mod seeders;

pub use app::{configure, create};
pub use modules::auth::User;
