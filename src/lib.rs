#![doc = concat!(
    include_str!("../doc/library.md"),
    "\n```rust,no_run\n",
    include_str!("../examples/tagger.rs"),
    "\n```\n"
)]

pub mod agent;
pub mod applications;
mod images;
mod providers;
mod sessions;
pub mod tools;
