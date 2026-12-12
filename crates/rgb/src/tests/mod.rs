//! Integration tests against mock servers (OpenRGB SDK, WLED UDP and JSON, Razer Chroma
//! REST, the Nanoleaf OpenAPI with its UDP stream, the Govee LAN API) and simulated USB HID
//! devices (QMK keyboards, Roccat mice, Corsair coolers of both families).
//!
//! Everything runs on 127.0.0.1 with shortened timeouts; waits poll with deadlines.

mod coolit;
mod corsair;
mod fusion2;
mod govee;
mod hyperx;
mod manager;
mod nanoleaf;
mod openrgb;
mod qmk;
mod razer;
mod review_p12a2;
mod review_p12a3;
mod review_p12a4;
mod review_p12a6;
mod review_p12a7;
mod review_p5a10;
mod review_p5a3;
mod review_p5a5;
mod review_p5a6;
mod review_p5a7;
mod review_p5a9;
mod review_p5v2;
mod roccat;
mod status;
mod support;
mod wled;
