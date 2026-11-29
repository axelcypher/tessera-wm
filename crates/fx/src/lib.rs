//! # tessera-fx
//!
//! The Tessera FX service: animated shader wallpapers (a lightweight take on Wallpaper Engine)
//! and RGB device effects. It runs as its own process (`tessera-fx`), normally started and
//! supervised by the window manager daemon, and is controlled with `tesserac fx ...` over IPC.
//!
//! ## Packages
//!
//! Wallpapers and effects are *packages*: a directory with a manifest (`wallpaper.toml` or
//! `effect.toml`), an HLSL pixel shader and optional textures ([`package`]). The service
//! prepends a generated preamble (constant buffer, textures, parameter `#define`s, a `#line`
//! directive) to the author's shader ([`shader`]) and compiles it with `D3DCompile` (`ps_5_0`).
//! Package directories are watched; saving a file recompiles it within a fraction of a second
//! ([`watch`]). `docs/wallpapers.md` is the author's reference.
//!
//! ## Architecture
//!
//! Everything that decides *what* to show is platform independent and unit tested on any OS:
//!
//! * [`service::Service`] — the state machine. It owns the configuration, the package
//!   registries, runtime overrides (`tesserac fx wallpaper/effect/pause`), monitors, pause
//!   inputs and errors, answers IPC requests and computes a declarative [`plan::RenderPlan`],
//!   a [`plan::WindowConfig`] and whether audio capture runs.
//! * [`pause::decide`] — the pause policy as a pure function; [`monitors`] — monitor order and
//!   coverage geometry; [`host`] — choosing the desktop window that hosts the wallpaper.
//! * [`layers`] — scenes: when a surface with image layers renders its background, composites
//!   and looks at the cursor (the parallax math itself is `tessera_config::parallax`).
//! * [`audio`] — FFT analysis (16 log bands, smoothing, auto gain, beat detection);
//!   [`canvas`] — bilinear sampling of the RGB canvas and the workspace flash; [`rgb_frame`] —
//!   where the RGB canvas lies on the desktop for devices placed in desktop coordinates;
//!   [`schedule`] — frame pacing and clocks.
//! * [`widgets`] — widgets over the wallpaper (`[[wallpaper.widgets]]`): their placement per
//!   monitor, their simulation per frame and their draw lists (the audio trace itself is
//!   `tessera_config::trace`).
//! * [`lyrics`] — the `lyrics` wallpaper widget: the text it shows for the latest result of the
//!   lyrics source (`tessera-lyrics`), its layout on a monitor and its picture with the shadow.
//! * [`homelab`] — the homelab status tiles: when their source (`tessera-homelab`) runs and what
//!   each tile shows where.
//! * [`control`] — the controller thread, IPC routing and the daemon subscription.
//!
//! The Windows layer (`win`, only compiled on Windows) executes the plan.
//!
//! ## Threads (Windows)
//!
//! | Thread | Owns | Talks to |
//! |---|---|---|
//! | main (UI) | all windows: a hidden control window and the wallpaper windows; power, session and WinEvent notifications | controller (inputs), render (window list) |
//! | `fx-control` | [`service::Service`], audio capture handle | render (plans), UI (window config), IPC (replies, notifications) |
//! | `fx-render` | the D3D11 device, swap chains, RGB canvas, `tessera_rgb::DeviceManager` | controller (shader status), UI (window released) |
//! | `fx-shaders` | `D3DCompile`, the bytecode cache, WIC decoding | render (prepared programs) |
//! | `fx-audio` | WASAPI loopback (MTA), only while needed | controller (status); shared analysis |
//! | `fx-lyrics`, `fx-lyrics-fetch` | the media session reader and the LRCLIB requests of `tessera-lyrics` (MTA), only while a lyrics widget is planned; paused with its surfaces | render (the text at each word) |
//! | `fx-homelab`, `fx-homelab-fetch` | the schedule and the HTTP requests (WinHTTP) of the status tiles (`tessera-homelab`), only while a tile is planned; paused with its surfaces | render (the latest result per query) |
//! | `fx-tile-click` | one click on a status tile: the desktop icon check (UI Automation) and opening the link | — |
//! | `fx-ipc` | tokio `current_thread` runtime with the named pipe server | controller |
//! | `fx-daemon` | subscription to the window manager (0.5 s → 5 s reconnect) | controller |
//! | `fx-config`, `fx-packages`, `fx-file-versions` | the file system work of the controller ([`offload`]): loading the configuration, scanning and watching the packages, the versions of image and video files | controller |
//! | `fx-video` | Media Foundation decoding of one video, also every access to its file | render (frames) |
//! | `fx-parent`, watchers | parent process wait, `notify` watchers | UI / controller |
//!
//! **Ownership choice.** Windows belong to the thread that creates them and their procedures run
//! there, while rendering must not stall the message loop (the wallpaper windows are children
//! of an Explorer window, which ties the two processes' input queues together). So the main
//! thread owns the windows and never blocks, and the render thread owns every GPU object,
//! including the swap chains of those windows. A window is destroyed only after the render
//! thread released its swap chain (or after a timeout), and teardown pumps messages while it
//! waits for the render thread, so DXGI calls that message the window cannot deadlock.
//!
//! The controller is the only writer of the service state; every other thread sends it events
//! through one channel, and IPC requests wait for their reply with a timeout. Plans are values:
//! the render thread reconciles its objects with the newest one, so a parameter change updates a
//! constant buffer without recompiling.
//!
//! ## Resource use
//!
//! Nothing renders while nothing is visible: paused surfaces present nothing, and when every
//! consumer is paused the render thread sleeps without a timer. Without wallpapers and RGB no
//! GPU device exists. Frames are paced by a high resolution waitable timer at
//! `min(config fps, package fps)` with at most one queued frame, and audio capture only runs
//! while an audio reactive package or an audio widget is visible. The lyrics source only runs
//! while a lyrics widget is planned and sleeps until the next word; a lyrics widget is rasterized
//! (DirectWrite into a bitmap in memory) only when its text or settings change and costs one
//! textured quad per frame, and a still wallpaper draws one frame per word. The status tiles
//! fetch at their `refresh` interval (15 s by default) only while a surface with a tile is
//! visible, and a tile is rasterized (Direct2D) only when what it shows changes; mouse clicks
//! are watched (raw input) only while a tile with a link is shown.

#![warn(missing_docs)]

pub mod audio;
pub mod canvas;
pub mod capture;
pub mod cli;
pub mod control;
pub mod gpu_guard;
pub mod homelab;
pub mod host;
pub mod layers;
pub mod lyrics;
pub mod monitors;
pub mod offload;
pub mod package;
pub mod pause;
pub mod plan;
pub mod playlist;
pub mod rgb_frame;
pub mod schedule;
pub mod service;
pub mod shader;
pub mod watch;
pub mod widgets;

#[cfg(any(windows, test))]
mod rgb_ext;

#[cfg(test)]
mod review_p9a13;
#[cfg(test)]
mod review_p9a14;
#[cfg(test)]
mod review_p9a15;
#[cfg(test)]
mod review_p9a16;
#[cfg(test)]
mod review_p9a17;

#[cfg(windows)]
pub mod win;
