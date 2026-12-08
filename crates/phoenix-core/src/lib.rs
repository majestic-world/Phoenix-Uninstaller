//! Windows logic for Phoenix Uninstaller: inventory, uninstall queue, leftover
//! scan, guard and removal. Free of UI dependencies so it can be tested headless.

pub mod date;
pub mod elevation;
pub mod env;
pub mod guard;
pub mod inventory;
pub mod leftovers;
pub mod removal;
pub mod uninstall;

mod com;
mod icon;
mod matching;
mod paths;
mod registry;
mod registry_cache;
