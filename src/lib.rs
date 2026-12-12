//! tokencraft: one stateless toolchain. It reads only the files it is given, writes only what it
//! is told to, keeps no cache or config, and gives the same output for the same input.

mod a64;
mod build;
mod check;
mod cli;
mod diag;
mod interp;
mod lex;
mod stdlib;
mod syntax;
#[cfg(target_arch = "wasm32")]
mod wasm;
mod x64;

pub use cli::{command, Host};
