//! The native workbench and its presentation model. The host owns I/O and
//! connection lifecycle. Views submit typed actions and never open a port.
#![forbid(unsafe_code)]

mod components;
mod composer;
mod panels;
mod plotter;
mod terminal;
mod theme;
pub mod workbench;
pub use terminal::state::ViewSnapshot;
pub use workbench::model::*;
pub use workbench::{key, view};
