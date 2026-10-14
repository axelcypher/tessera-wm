//! Integration tests against mock servers (OpenRGB SDK, WLED UDP and JSON, Razer Chroma REST).
//!
//! Everything runs on 127.0.0.1 with shortened timeouts; waits poll with deadlines.

mod manager;
mod openrgb;
mod razer;
mod support;
mod wled;
