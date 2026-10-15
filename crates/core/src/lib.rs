//! # tessera-core
//!
//! Platform independent window management logic of Tessera: geometry, tiling layouts, window
//! rules, the command language and the window manager state machine.
//!
//! Nothing in this crate talks to the operating system. The Windows daemon feeds
//! [`event::Event`]s and [`command::Command`]s into a [`wm::WindowManager`] and applies the
//! resulting [`event::Effect`]s. This separation makes the complete window management behaviour
//! deterministic and testable on any platform.
//!
//! [`canvas`] defines virtual desktop coordinates and the desktop canvas that pictures and device
//! layouts spanning several monitors share.

#![warn(missing_docs)]

pub mod canvas;
pub mod color;
pub mod command;
pub mod event;
pub mod geometry;
pub mod layout;
pub mod model;
pub mod navigation;
pub mod rules;
pub mod settings;
pub mod snapshot;
pub mod window;
pub mod wm;

pub use canvas::{CanvasView, DesktopCanvas};
pub use color::Color;
pub use command::Command;
pub use event::{BorderKind, Effect, Event, Stackbar, StackbarTab};
pub use geometry::{Direction, Point, Rect, Sides};
pub use layout::Layout;
pub use model::MonitorInfo;
pub use settings::WmSettings;
pub use snapshot::{SessionState, StateSnapshot};
pub use window::{WindowFlags, WindowId, WindowInfo};
pub use wm::{CommandError, SettingsError, WindowManager};
