#[path = "support/application.rs"]
mod application;
#[path = "support/mcp.rs"]
mod mcp;
#[path = "support/providers.rs"]
mod providers;
#[path = "support/proxy.rs"]
mod proxy;
#[path = "support/settings.rs"]
mod settings;
#[path = "support/tools.rs"]
mod tools;

pub use application::*;
pub use mcp::*;
pub use providers::*;
pub use proxy::*;
pub use settings::*;
pub use tools::*;

pub const ASTEROIDS_PLAN_PROMPT: &str = "Write a proof-of-concept plan for a monochrome, 2D, low-poly Asteroids game in Bevy. Under ## Requirements, describe the game’s behavior without implementation details. Under ## User scenarios, write scenarios derived from those requirements. Name each scenario using ### 1. User ...";
