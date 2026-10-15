//! Integration tests against mock servers (OpenRGB SDK, WLED UDP and JSON, Razer Chroma
//! REST, the Nanoleaf OpenAPI with its UDP stream, the Govee LAN API).
//!
//! Everything runs on 127.0.0.1 with shortened timeouts; waits poll with deadlines.

mod govee;
mod manager;
mod nanoleaf;
mod openrgb;
mod qmk;
mod razer;
mod review_p5v2;
mod support;
mod wled;
