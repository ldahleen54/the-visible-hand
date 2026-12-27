//! Town Sim: a self-contained town economy that runs on its own.
//!
//! The simulation (`sim`) has no graphics and no I/O, so it can run headless at full speed.
//! The viewer (`src/bin/view.rs`) and the benchmark runner (`src/bin/headless.rs`) sit on top.

pub mod config;
pub mod game;
pub mod rng;
pub mod sim;
pub mod vote;

pub use config::Config;
pub use rng::os_seed;
pub use sim::{
    AXE, BASKET, Cause, Choice, FERT, FOOD, Family, FamilySummary, GOOD_NAMES, CURED, GOODS, Ground, HOE, IRON, MEAT, SALT, Kind, NONE, Npc, Sim, TOOLS, Task, Tile,
    Traits, Unit, WHEAT, WOOD, Workshop,
};
