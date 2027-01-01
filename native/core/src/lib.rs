pub mod canvas;
pub mod chats;
pub mod draw;
pub mod frac;
pub mod helper;
pub mod hub;
pub mod index;
pub mod model;
pub mod models;
pub mod mood;
pub mod parse;
pub mod poke;
pub mod reader;
pub mod reels;
pub mod safe;
pub mod split;
pub mod store;
pub mod ticktick;
pub mod tumblr;
pub mod v1;
pub mod vault;
pub mod views;

/// What the app is called, everywhere a person can read it. Changing this line, `APP` in
/// `bundle.sh` and the Raymarch entry renames it; ids and folders on disk keep `tdx`.
pub const APP: &str = "bedroq";
