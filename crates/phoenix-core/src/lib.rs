//! Windows logic for Phoenix Uninstaller: inventory, uninstall queue, leftover
//! scan, guard and removal. Free of UI dependencies so it can be tested headless.

pub mod date;
pub mod elevation;
pub mod env;
mod icon;
pub mod inventory;
mod paths;
mod registry;
pub mod uninstall;
