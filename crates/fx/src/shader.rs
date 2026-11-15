//! Shader source assembly: the generated HLSL preamble, the matching Rust constant buffer
//! layout, mapping compiler messages back to the author's file, and the bytecode cache key.
//!
//! An assembled shader looks like this:
//!
//! ```text
//! // tessera-fx preamble ...           <- generated, PREAMBLE lines
//! cbuffer Frame : register(b0) { ... }
//! Texture2D t0 : register(t0); ...
//! #define speed params[0].x
//! #line 1 "shader.hlsl"
//! <the author's shader.hlsl>
//! ```
//!
//! The `#line` directive makes the compiler report positions relative to the author's file.
//! [`rewrite_compile_errors`] additionally maps positions that are reported against the
//! assembled source (some compilers ignore `#line` for certain diagnostics) and limits the size
//! of the message.

use std::fmt::Write as _;

use crate::package::manifest::ParamSpec;

/// Name given to the assembled source when compiling; errors inside the generated preamble
/// are reported against this name.
pub const PREAMBLE_SOURCE_NAME: &str = "tessera-preamble";

/// Shader model used for wallpapers and effects.
pub const PIXEL_TARGET: &str = "ps_5_0";

/// Entry point of package shaders.
pub const ENTRY_POINT: &str = "main";

/// Bumped whenever the preamble or the cache format changes, invalidating cached bytecode.
pub const CACHE_FORMAT_VERSION: u32 = 4;

/// `workspace_changed` before the first observed workspace switch (and its upper bound): one
/// day, i.e. "long ago" for any transition an author would animate.
pub const WORKSPACE_CHANGED_NEVER: f32 = 86_400.0;

/// Per-frame constants, laid out exactly like `cbuffer Frame` in the preamble.
///
/// HLSL packs constant buffers into 16-byte registers: a scalar or vector never straddles a
/// register boundary and every array element starts a new register. The members are declared
/// in the documented order (see `docs/wallpapers.md`); the gaps the HLSL packing rules leave
/// are explicit `_pad` members here, so the struct can be copied byte for byte into the GPU
/// buffer. The layout is verified by unit tests against an independent implementation of the
/// packing rules, and at compile time by the offsets in `FIELDS` being strictly increasing.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameConstants {
    /// Seconds since the wallpaper started (wraps every [`TIME_WRAP_SECONDS`]).
    pub time: f32,
    /// Seconds since the previous frame.
    pub delta: f32,
    /// Frame counter.
    pub frame: u32,
    /// Padding: `resolution` (a `float2`) would straddle the first register.
    pub _pad0: u32,
    /// Render target size in pixels.
    pub resolution: [f32; 2],
    /// Cursor position, normalized to the surface (0 when the package does not request it).
    pub mouse: [f32; 2],
    /// Overall loudness (0..1).
    pub audio_level: f32,
    /// Low frequencies (0..1).
    pub audio_bass: f32,
    /// Mid frequencies (0..1).
    pub audio_mid: f32,
    /// High frequencies (0..1).
    pub audio_treble: f32,
    /// 16 logarithmically spaced bands (40 Hz – 16 kHz), four per element.
    pub audio_bands: [[f32; 4]; 4],
    /// Window manager index of the monitor (0 in span mode and for effects).
    pub monitor_index: u32,
    /// `resolution.x / resolution.y`.
    pub aspect: f32,
    /// Index of the workspace shown on the monitor (span mode and effects: the focused
    /// monitor), 0 without the window manager.
    pub workspace_index: u32,
    /// Number of workspaces of that monitor (0 = unknown: no window manager).
    pub workspace_count: u32,
    /// Seconds since the shown workspace of that monitor changed ([`WORKSPACE_CHANGED_NEVER`]
    /// before the first switch).
    pub workspace_changed: f32,
    /// Seconds since local midnight.
    pub local_time: f32,
    /// Padding: `date` (a `uint4`) starts a new register.
    pub _pad1: [u32; 2],
    /// Local date: year, month (1–12), day (1–31), weekday (0 = Monday … 6 = Sunday).
    pub date: [u32; 4],
    /// Package parameters in declaration order.
    pub params: [[f32; 4]; 16],
    /// This surface in the canvas: offset (`x`, `y`) and size (`z`, `w`) in canvas pixels (see
    /// [`tessera_config::desktop_space`]). Appended after `params`, so the offsets of the older
    /// members did not change.
    pub canvas_rect: [f32; 4],
    /// Size of the canvas in canvas pixels.
    pub canvas_size: [f32; 2],
    /// Padding to a full register.
    pub _pad2: [f32; 2],
}

impl FrameConstants {
    /// Sets the canvas inputs: `view` in the desktop canvas, or (`None`) the surface as its own
    /// canvas of `resolution` pixels, so that `canvas_uv(uv) == uv` and
    /// `canvas_pos(uv) == pos.xy` there.
    pub fn set_canvas(&mut self, view: Option<&tessera_config::desktop_space::CanvasView>) {
        match view {
            Some(v) => {
                self.canvas_rect = [v.offset[0] as f32, v.offset[1] as f32, v.size[0] as f32, v.size[1] as f32];
                self.canvas_size = [v.canvas[0] as f32, v.canvas[1] as f32];
            }
            None => {
                let [w, h] = self.resolution;
                self.canvas_rect = [0.0, 0.0, w, h];
                self.canvas_size = [w, h];
            }
        }
    }
}

/// `time` wraps after this many seconds to keep `f32` precision (at 4 hours the resolution is
/// still below 1 ms). 14400 is divisible by most loop periods an author would choose.
pub const TIME_WRAP_SECONDS: f64 = 14_400.0;

/// One member of the constant buffer: HLSL type, name, array length (0 = no array), Rust
/// byte offset, and documentation for the generated preamble.
struct Field {
    ty: &'static str,
    name: &'static str,
    array: usize,
    offset: usize,
    doc: &'static str,
}

/// The single source of truth for the cbuffer declaration (HLSL members only; the Rust
/// padding members have no HLSL counterpart because the packing rules insert the gaps).
const FIELDS: &[Field] = &[
    Field {
        ty: "float",
        name: "time",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, time),
        doc: "seconds since start (wraps every 4 h)",
    },
    Field {
        ty: "float",
        name: "delta",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, delta),
        doc: "seconds since the previous frame",
    },
    Field {
        ty: "uint",
        name: "frame",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, frame),
        doc: "frame counter",
    },
    Field {
        ty: "float2",
        name: "resolution",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, resolution),
        doc: "render target size in pixels",
    },
    Field {
        ty: "float2",
        name: "mouse",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, mouse),
        doc: "cursor, 0..1 from the top-left (needs mouse = true)",
    },
    Field {
        ty: "float",
        name: "audio_level",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, audio_level),
        doc: "loudness 0..1 (needs audio = true)",
    },
    Field {
        ty: "float",
        name: "audio_bass",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, audio_bass),
        doc: "40-260 Hz, 0..1",
    },
    Field {
        ty: "float",
        name: "audio_mid",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, audio_mid),
        doc: "260-3600 Hz, 0..1",
    },
    Field {
        ty: "float",
        name: "audio_treble",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, audio_treble),
        doc: "3.6-16 kHz, 0..1",
    },
    Field {
        ty: "float4",
        name: "audio_bands",
        array: 4,
        offset: std::mem::offset_of!(FrameConstants, audio_bands),
        doc: "16 log-spaced bands, see audio_band(i)",
    },
    Field {
        ty: "uint",
        name: "monitor_index",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, monitor_index),
        doc: "monitor index (window manager order)",
    },
    Field {
        ty: "float",
        name: "aspect",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, aspect),
        doc: "resolution.x / resolution.y",
    },
    Field {
        ty: "uint",
        name: "workspace_index",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, workspace_index),
        doc: "workspace shown on this monitor",
    },
    Field {
        ty: "uint",
        name: "workspace_count",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, workspace_count),
        doc: "workspaces of this monitor (0 = unknown)",
    },
    Field {
        ty: "float",
        name: "workspace_changed",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, workspace_changed),
        doc: "seconds since the last switch (86400 = never)",
    },
    Field {
        ty: "float",
        name: "local_time",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, local_time),
        doc: "seconds since local midnight",
    },
    Field {
        ty: "uint4",
        name: "date",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, date),
        doc: "year, month, day, weekday (0 = Monday)",
    },
    Field {
        ty: "float4",
        name: "params",
        array: 16,
        offset: std::mem::offset_of!(FrameConstants, params),
        doc: "package parameters (use the #defines below)",
    },
    Field {
        ty: "float4",
        name: "tessera_canvas_rect",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, canvas_rect),
        doc: "this surface in the canvas: offset xy, size zw",
    },
    Field {
        ty: "float2",
        name: "tessera_canvas_size",
        array: 0,
        offset: std::mem::offset_of!(FrameConstants, canvas_size),
        doc: "canvas size in pixels (span = \"desktop\": all monitors)",
    },
];

/// Helper functions of the preamble (after the textures); their names are reserved like the
/// constant buffer members.
const HELPERS: &[(&str, &str)] = &[
    ("audio_band", "float audio_band(uint i) { return audio_bands[min(i, 15u) >> 2][min(i, 15u) & 3u]; }"),
    (
        "tessera_canvas_pos",
        "float2 tessera_canvas_pos(float2 uv) { return tessera_canvas_rect.xy + uv * tessera_canvas_rect.zw; }",
    ),
    (
        "tessera_canvas_uv",
        "float2 tessera_canvas_uv(float2 uv) { return tessera_canvas_pos(uv) / max(tessera_canvas_size, 1.0); }",
    ),
];

/// Short names of the canvas inputs (`#define`s after the helpers). The canvas inputs are newer
/// than the rest of the preamble, so a shader written before them may use these names for its
/// own helpers or globals: the preamble leaves out the short name a shader (or a parameter)
/// declares itself, and the long name always works.
const SHORT_NAMES: &[(&str, &str, &str)] = &[
    ("canvas_rect", "tessera_canvas_rect", ""),
    ("canvas_size", "tessera_canvas_size", ""),
    ("canvas_pos", "tessera_canvas_pos", "canvas pixels of uv"),
    ("canvas_uv", "tessera_canvas_uv", "0..1 over the canvas"),
];

/// Compile time check that the declaration order of [`FIELDS`] matches the Rust layout.
const _: () = {
    let mut i = 1;
    while i < FIELDS.len() {
        assert!(FIELDS[i - 1].offset < FIELDS[i].offset, "FIELDS must follow the FrameConstants layout");
        i += 1;
    }
    assert!(std::mem::size_of::<FrameConstants>().is_multiple_of(16), "constant buffers are multiples of 16 bytes");
};

/// The static part of the preamble shared by every package.
fn write_static_preamble(out: &mut String) {
    out.push_str("// ---- tessera-fx preamble (generated; do not edit) ----\n");
    out.push_str("cbuffer Frame : register(b0)\n{\n");
    for f in FIELDS {
        let decl =
            if f.array > 0 { format!("{} {}[{}];", f.ty, f.name, f.array) } else { format!("{} {};", f.ty, f.name) };
        let _ = writeln!(out, "    {decl:<28}// {}", f.doc);
    }
    out.push_str("};\n");
    for slot in 0..4 {
        let _ = writeln!(out, "Texture2D t{slot} : register(t{slot});");
    }
    out.push_str("SamplerState samp : register(s0);  // linear filtering, wrap addressing\n");
    for (_, helper) in HELPERS {
        out.push_str(helper);
        out.push('\n');
    }
}

/// The generated preamble for a package with the given parameters, ending with a `#line`
/// directive that maps the following line to line 1 of `entry`.
#[must_use]
pub fn preamble(params: &[ParamSpec], entry: &str) -> String {
    preamble_for(params, entry, "")
}

/// The preamble in front of `user_source`: without the short canvas names that the shader or a
/// parameter declares itself.
fn preamble_for(params: &[ParamSpec], entry: &str, user_source: &str) -> String {
    let mut out = String::with_capacity(2048);
    write_static_preamble(&mut out);
    for (short, long, doc) in SHORT_NAMES {
        if params.iter().any(|p| p.id == *short) || declares(user_source, short) {
            continue;
        }
        if doc.is_empty() {
            let _ = writeln!(out, "#define {short} {long}");
        } else {
            let _ = writeln!(out, "#define {short} {long}  // {doc}");
        }
    }
    for (index, p) in params.iter().enumerate() {
        let _ = writeln!(out, "#define {} {}  // {}", p.id, p.ty.hlsl_expr(index), p.ty.hlsl_type());
    }
    let file = entry.rsplit('/').next().unwrap_or(entry).replace(['"', '\\'], "_");
    let _ = writeln!(out, "#line 1 \"{file}\"");
    out
}

/// A shader ready for compilation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssembledSource {
    /// Preamble plus user source.
    pub text: String,
    /// Number of preamble lines in front of the user's line 1.
    pub preamble_lines: usize,
    /// File name used in the `#line` directive.
    pub file_name: String,
}

/// Prepends the preamble to the author's shader.
#[must_use]
pub fn assemble(params: &[ParamSpec], entry: &str, user_source: &str) -> AssembledSource {
    let pre = preamble_for(params, entry, user_source);
    let preamble_lines = pre.lines().count();
    let mut text = pre;
    text.push_str(user_source);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    let file_name = entry.rsplit('/').next().unwrap_or(entry).replace(['"', '\\'], "_");
    AssembledSource { text, preamble_lines, file_name }
}

/// Whether HLSL `source` declares `name` itself (a function, global, parameter, local, member or
/// macro of that name) instead of only using it: `name` follows another identifier (a type, or
/// `define`), as in `float2 canvas_uv(` or `#define canvas_size`. Comments and strings are
/// skipped. Declarations in a list after a comma (`float2 a, canvas_size;`) are not recognised.
fn declares(source: &str, name: &str) -> bool {
    /// Identifiers that come before a name without declaring it.
    const USES: &[&str] = &["return", "else", "case", "do", "ifdef", "ifndef", "defined", "undef", "elif", "if"];
    let is_identifier = |t: &str| t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    let mut previous: Option<&str> = None;
    for token in hlsl_tokens(source) {
        if token == name && previous.is_some_and(|p| is_identifier(p) && !USES.contains(&p)) {
            return true;
        }
        previous = Some(token);
    }
    false
}

/// The tokens of HLSL source, roughly: identifiers, numbers and single punctuation characters,
/// without comments, strings and white space.
fn hlsl_tokens(source: &str) -> impl Iterator<Item = &str> {
    let bytes = source.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        loop {
            let rest = bytes.get(i..)?;
            let first = *rest.first()?;
            let len = if first.is_ascii_whitespace() {
                i += 1;
                continue;
            } else if rest.starts_with(b"//") {
                i += rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len());
                continue;
            } else if rest.starts_with(b"/*") {
                i += rest.windows(2).skip(2).position(|w| w == b"*/").map_or(rest.len(), |p| p + 4);
                continue;
            } else if first == b'"' {
                i += rest.iter().skip(1).position(|b| *b == b'"').map_or(rest.len(), |p| p + 2);
                continue;
            } else if first.is_ascii_alphanumeric() || first == b'_' {
                // Identifiers, and numbers such as `1.5e3f` (one token is enough for them).
                let number = first.is_ascii_digit();
                let part = |b: &u8| b.is_ascii_alphanumeric() || *b == b'_' || (number && *b == b'.');
                rest.iter().position(|b| !part(b)).unwrap_or(rest.len())
            } else {
                // One character (a multi-byte character as a whole, keeping slices on boundaries).
                source.get(i..).and_then(|s| s.chars().next()).map_or(1, char::len_utf8)
            };
            let token = source.get(i..i + len)?;
            i += len;
            return Some(token);
        }
    })
}

/// Maximum number of lines kept from a compiler message.
const MAX_ERROR_LINES: usize = 24;
/// Maximum size of a compiler message.
const MAX_ERROR_BYTES: usize = 4096;

/// Rewrites a compiler message for the author:
///
/// * positions reported against the assembled source ([`PREAMBLE_SOURCE_NAME`]) that lie in
///   the user part are converted to `file_name(line,...)`; positions inside the preamble are
///   labelled as such,
/// * absolute paths in front of `file_name(` are removed,
/// * the message is limited to a readable size.
#[must_use]
pub fn rewrite_compile_errors(raw: &str, source: &AssembledSource) -> String {
    let mut out = String::new();
    for (count, line) in raw.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).enumerate() {
        if count == MAX_ERROR_LINES || out.len() >= MAX_ERROR_BYTES {
            out.push_str("... (further messages omitted)\n");
            break;
        }
        out.push_str(&rewrite_line(line, source));
        out.push('\n');
    }
    let mut out = out.trim_end().to_owned();
    if out.len() > MAX_ERROR_BYTES {
        let mut cut = MAX_ERROR_BYTES;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str(" ...");
    }
    out
}

fn rewrite_line(line: &str, source: &AssembledSource) -> String {
    if let Some(pos) = line.find(PREAMBLE_SOURCE_NAME)
        && let Some(rest) = line[pos + PREAMBLE_SOURCE_NAME.len()..].strip_prefix('(')
    {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(n) = digits.parse::<usize>() {
            let tail = &rest[digits.len()..];
            return if n > source.preamble_lines {
                format!("{}({}{tail}", source.file_name, n - source.preamble_lines)
            } else {
                format!("generated preamble (line {n}{tail} [check parameter ids and redefinitions]")
            };
        }
    }
    // `C:\some\dir\shader.hlsl(3,5)` -> `shader.hlsl(3,5)`
    let needle = format!("{}(", source.file_name);
    if let Some(pos) = line.find(&needle)
        && pos > 0
        && line[..pos].ends_with(['\\', '/'])
    {
        return line[pos..].to_owned();
    }
    line.to_owned()
}

/// 64-bit FNV-1a, a stable hash (unlike `DefaultHasher`, whose output may change between Rust
/// releases) used for cache file names and change detection.
#[derive(Debug, Clone, Copy)]
pub struct Fnv1a(u64);

impl Default for Fnv1a {
    fn default() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv1a {
    /// Feeds bytes.
    pub fn write(&mut self, bytes: &[u8]) -> &mut Self {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        self
    }

    /// Feeds a length-prefixed field so that field boundaries are unambiguous.
    pub fn field(&mut self, bytes: &[u8]) -> &mut Self {
        self.write(&(bytes.len() as u64).to_le_bytes()).write(bytes)
    }

    /// The hash value.
    #[must_use]
    pub const fn finish(&self) -> u64 {
        self.0
    }
}

/// Cache key of compiled bytecode: covers the assembled source, the target profile, the entry
/// point, the compiler flags and the cache format version.
#[must_use]
pub fn cache_key(source: &str, target: &str, entry: &str, flags: u32) -> u64 {
    Fnv1a::default()
        .field(&CACHE_FORMAT_VERSION.to_le_bytes())
        .field(source.as_bytes())
        .field(target.as_bytes())
        .field(entry.as_bytes())
        .field(&flags.to_le_bytes())
        .finish()
}

/// File name of a cache entry.
#[must_use]
pub fn cache_file_name(key: u64) -> String {
    format!("{key:016x}.cso")
}

/// A cache file with its age and size, as input for [`files_to_prune`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheEntry {
    /// Path of the file.
    pub path: std::path::PathBuf,
    /// Modification time (older entries are removed first).
    pub modified: std::time::SystemTime,
    /// Size in bytes.
    pub size: u64,
}

/// Chooses the oldest cache entries to delete so that at most `max_files` files and
/// `max_bytes` bytes remain. Hot reload creates a new entry for every saved edit, so the cache
/// would otherwise grow without bound.
#[must_use]
pub fn files_to_prune(mut entries: Vec<CacheEntry>, max_files: usize, max_bytes: u64) -> Vec<std::path::PathBuf> {
    entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    let mut kept_bytes = 0u64;
    let mut remove = Vec::new();
    for (i, e) in entries.into_iter().enumerate() {
        if i < max_files && kept_bytes.saturating_add(e.size) <= max_bytes {
            kept_bytes += e.size;
        } else {
            remove.push(e.path);
        }
    }
    remove
}

/// Most compile failures [`FailureCache`] remembers.
pub const FAILURE_CACHE_SIZE: usize = 64;

/// Compile failures by [`cache_key`]: a source the compiler rejected (or that ran into the
/// time or memory limit of the isolated compiler, which costs up to half a minute) is not
/// compiled again until it changes, however often its program is requested (after a device
/// loss, `tesserac fx resume`, a playlist rotation). Kept in memory for the life of the
/// service, so a failure caused by a busy machine is retried after a restart; the oldest
/// entries are forgotten beyond [`FAILURE_CACHE_SIZE`].
#[derive(Debug, Clone, Default)]
pub struct FailureCache {
    entries: std::collections::VecDeque<(u64, String)>,
}

impl FailureCache {
    /// The message of the failure remembered for `key`.
    #[must_use]
    pub fn get(&self, key: u64) -> Option<&str> {
        self.entries.iter().find(|(k, _)| *k == key).map(|(_, m)| m.as_str())
    }

    /// Remembers that compiling the source with `key` failed with `message`.
    pub fn insert(&mut self, key: u64, message: String) {
        self.entries.retain(|(k, _)| *k != key);
        self.entries.push_back((key, message));
        while self.entries.len() > FAILURE_CACHE_SIZE {
            self.entries.pop_front();
        }
    }
}

/// The built-in fullscreen triangle vertex shader. Three vertices without a vertex buffer
/// cover the viewport; `uv` is 0..1 from the top-left corner.
pub const FULLSCREEN_VS: &str = r"
struct VsOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
VsOut main(uint id : SV_VertexID)
{
    VsOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    o.uv = uv;
    return o;
}
";

/// Vertex shader target.
pub const VERTEX_TARGET: &str = "vs_5_0";

/// Copies a texture with bilinear filtering (used to upscale when `render_scale < 1`).
pub const BLIT_PS: &str = r"
Texture2D src : register(t0);
SamplerState samp : register(s0);
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    return float4(src.SampleLevel(samp, uv, 0).rgb, 1.0);
}
";

/// Draws the picture of a lyrics widget's text (premultiplied alpha) as it is; the viewport is
/// the picture's place on the surface, at its own size, and the blend state draws it over the
/// frame.
pub const TEXT_PS: &str = r"
Texture2D src : register(t0);
SamplerState samp : register(s0);
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    return src.SampleLevel(samp, uv, 0);
}
";

/// Draws the picture of [`TEXT_PS`] turned and moved: a word that broke off a line and falls
/// away. The viewport covers the area of the moved picture; every pixel is mapped back to the
/// picture's texture coordinates with a 2×3 transform, and is transparent outside the picture.
/// The colours are premultiplied, so the opacity scales all four channels. See
/// [`TextMovedConstants`] and [`crate::lyrics::moved_picture`].
pub const TEXT_MOVED_PS: &str = r"
Texture2D src : register(t0);
SamplerState samp : register(s0);
cbuffer Moved : register(b0) { float4 row0; float4 row1; float4 fade; };
float4 main(float4 pos : SV_Position, float2 unused : TEXCOORD0) : SV_Target
{
    float2 uv = float2(dot(row0.xy, pos.xy) + row0.z, dot(row1.xy, pos.xy) + row1.z);
    if (any(uv < 0.0) || any(uv > 1.0)) return 0;
    return src.SampleLevel(samp, uv, 0) * fade.x;
}
";

/// Constants of [`TEXT_MOVED_PS`] (`cbuffer Moved`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TextMovedConstants {
    /// First row of the transform from target pixels to texture coordinates (`x`, `y`, offset;
    /// `w` unused).
    pub row0: [f32; 4],
    /// Second row.
    pub row1: [f32; 4],
    /// The opacity in `x` (the rest unused).
    pub fade: [f32; 4],
}

impl TextMovedConstants {
    /// Constants for a picture mapped back with `transform` (see
    /// [`crate::lyrics::moved_picture`]) at `opacity`.
    #[must_use]
    pub fn new(transform: [[f32; 3]; 2], opacity: f32) -> Self {
        let [a, b] = transform;
        Self {
            row0: [a[0], a[1], a[2], 0.0],
            row1: [b[0], b[1], b[2], 0.0],
            fade: [opacity.clamp(0.0, 1.0), 0.0, 0.0, 0.0],
        }
    }
}

/// Box-filters a region of a large texture into the small RGB canvas: 4x4 bilinear taps
/// spread over the footprint of the destination pixel, so thin details are averaged instead of
/// aliased. `region` selects the sampled part of the source (`xy` = offset, `zw` = size in
/// normalized source coordinates; the whole texture is `(0, 0, 1, 1)`), which lets a spanned
/// wallpaper be sampled on one monitor only. See [`DownsampleConstants`].
pub const DOWNSAMPLE_PS: &str = r"
Texture2D src : register(t0);
SamplerState samp : register(s0);
cbuffer Downsample : register(b0) { float4 region; float2 footprint; float2 _pad; };
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float2 base = region.xy + uv * region.zw;
    float3 acc = 0;
    [unroll] for (int y = 0; y < 4; y++)
    {
        [unroll] for (int x = 0; x < 4; x++)
        {
            float2 o = (float2(x, y) - 1.5) * 0.25 * footprint;
            acc += src.SampleLevel(samp, base + o, 0).rgb;
        }
    }
    return float4(acc / 16.0, 1.0);
}
";

/// Reduces a duplicated desktop image (screen capture) with 8×8 bilinear taps per destination
/// pixel. Coordinates of the displayed picture are mapped to the image (which is in the
/// monitor's unrotated orientation) with a 2×3 transform; see [`CaptureConstants`].
pub const CAPTURE_PS: &str = r"
Texture2D src : register(t0);
SamplerState samp : register(s0);
cbuffer Capture : register(b0) { float4 row0; float4 row1; float2 footprint; float2 _pad; };
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float3 acc = 0;
    [unroll] for (int y = 0; y < 8; y++)
    {
        [unroll] for (int x = 0; x < 8; x++)
        {
            float3 p = float3(uv + (float2(x, y) - 3.5) * 0.125 * footprint, 1.0);
            acc += src.SampleLevel(samp, float2(dot(row0.xyz, p), dot(row1.xyz, p)), 0).rgb;
        }
    }
    return float4(acc / 64.0, 1.0);
}
";

/// Constants of [`CAPTURE_PS`] (`cbuffer Capture`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CaptureConstants {
    /// First row of the picture-to-image transform (`x`, `y`, offset; `w` unused).
    pub row0: [f32; 4],
    /// Second row.
    pub row1: [f32; 4],
    /// Size of one destination pixel in picture coordinates.
    pub footprint: [f32; 2],
    /// Padding to a full register.
    pub _pad: [f32; 2],
}

impl CaptureConstants {
    /// Constants for reducing the picture into a `width` × `height` target with `transform`
    /// (see [`crate::capture::rotation_transform`]).
    #[must_use]
    pub fn new(transform: [[f32; 3]; 2], width: u32, height: u32) -> Self {
        let [a, b] = transform;
        Self {
            row0: [a[0], a[1], a[2], 0.0],
            row1: [b[0], b[1], b[2], 0.0],
            footprint: [1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32],
            _pad: [0.0; 2],
        }
    }
}

/// Constants of [`DOWNSAMPLE_PS`] (`cbuffer Downsample`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DownsampleConstants {
    /// Sampled part of the source: offset (`x`, `y`) and size (`z`, `w`), normalized.
    pub region: [f32; 4],
    /// Size of one destination pixel in normalized source coordinates.
    pub footprint: [f32; 2],
    /// Padding to a full register.
    pub _pad: [f32; 2],
}

impl DownsampleConstants {
    /// Constants for downsampling `region` of the source into a `width` x `height` target.
    #[must_use]
    pub fn new(region: [f32; 4], width: u32, height: u32) -> Self {
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;
        Self { region, footprint: [region[2] / w, region[3] / h], _pad: [0.0; 2] }
    }
}

/// Draws an image or video background (`t0`, premultiplied RGBA) over its fill colour: the
/// texture coordinates of the surface are `uv * transform.xy + transform.zw`
/// (`tessera_config::media::texture_transform`). Outside 0..1 the fill colour shows, unless the
/// picture is tiled (`flags.x`; the sampler then wraps). `flags.y` ignores the alpha channel (a
/// video frame's is undefined).
pub const MEDIA_PS: &str = r"
cbuffer Media : register(b0) { float4 transform; float4 fill; float4 flags; };
Texture2D picture : register(t0);
SamplerState samp : register(s0);
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float2 t = uv * transform.xy + transform.zw;
    float inside = flags.x > 0.5 ? 1.0 : step(0.0, t.x) * step(t.x, 1.0) * step(0.0, t.y) * step(t.y, 1.0);
    float4 c = picture.Sample(samp, t);
    c.a = flags.y > 0.5 ? 1.0 : c.a;
    c *= inside;
    return float4(fill.rgb * (1.0 - c.a) + c.rgb, 1.0);
}
";

/// Constants of [`MEDIA_PS`] (`cbuffer Media`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MediaConstants {
    /// Surface `uv` to texture coordinates: `uv * [x, y] + [z, w]`.
    pub transform: [f32; 4],
    /// The colour around the picture (straight RGB; alpha unused).
    pub fill: [f32; 4],
    /// `x`: the picture repeats (tiles); `y`: ignore the picture's alpha.
    pub flags: [f32; 4],
}

/// The most image layers [`COMPOSITE_PS`] draws.
pub const MAX_LAYERS: usize = 4;

/// Draws the image layers of a scene over its background (`t0`, the background frame; `t1` to
/// `t4`, the layers as premultiplied RGBA; a linear clamping sampler). A layer is visible where
/// its texture coordinates lie inside the image; unused layers have opacity 0 and no texture.
pub const COMPOSITE_PS: &str = r"
cbuffer Layers : register(b0)
{
    float4 transform[4];   // layer uv = uv * xy + zw
    float4 opacity;        // per layer (0 = unused)
};
Texture2D background : register(t0);
Texture2D layer0 : register(t1);
Texture2D layer1 : register(t2);
Texture2D layer2 : register(t3);
Texture2D layer3 : register(t4);
SamplerState samp : register(s0);
float3 over(float3 c, Texture2D t, float2 uv, float4 tr, float alpha)
{
    float2 luv = uv * tr.xy + tr.zw;
    float2 inside = step(float2(0.0, 0.0), luv) * step(luv, float2(1.0, 1.0));
    float4 s = t.Sample(samp, luv) * (alpha * inside.x * inside.y);
    return c * (1.0 - s.a) + s.rgb;
}
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float3 c = background.SampleLevel(samp, uv, 0).rgb;
    c = over(c, layer0, uv, transform[0], opacity.x);
    c = over(c, layer1, uv, transform[1], opacity.y);
    c = over(c, layer2, uv, transform[2], opacity.z);
    c = over(c, layer3, uv, transform[3], opacity.w);
    return float4(c, 1.0);
}
";

/// Constants of [`COMPOSITE_PS`] (`cbuffer Layers`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LayerConstants {
    /// Per layer: texture coordinates `uv * [x, y] + [z, w]`
    /// ([`tessera_config::parallax::uv_transform`]).
    pub transform: [[f32; 4]; MAX_LAYERS],
    /// Per layer opacity (0 = not drawn).
    pub opacity: [f32; MAX_LAYERS],
}

/// The constant buffer shared by the widget shaders ([`TRACE_VS`], [`TRACE_PS`],
/// [`TRACE_COMPOSITE_PS`]); see [`TraceConstants`].
#[cfg(test)]
const TRACE_CBUFFER: &str = "cbuffer Trace : register(b0) { float2 target; float glow_radius; float glow; float4 color; float2 origin; float2 _pad; };";

/// Widgets, first pass: draws line segments with round ends (capsules, one instance each:
/// `TEXCOORD0` = both ends in surface pixels, `TEXCOORD1` = radius and opacity) as quads large
/// enough for the line and its glow, in the coverage target of the widget's area (which starts
/// at `origin` on the surface).
pub const TRACE_VS: &str = r"
cbuffer Trace : register(b0) { float2 target; float glow_radius; float glow; float4 color; float2 origin; float2 _pad; };
struct VsIn { float4 ends : TEXCOORD0; float2 shape : TEXCOORD1; uint id : SV_VertexID; };
struct VsOut { float4 pos : SV_Position; nointerpolation float4 ends : TEXCOORD0; nointerpolation float2 shape : TEXCOORD1; };
VsOut main(VsIn i)
{
    // Surface pixels to pixels of the coverage target (the widget's area).
    float2 a = i.ends.xy - origin;
    float2 b = i.ends.zw - origin;
    float2 d = b - a;
    float len = length(d);
    float2 dir = len > 0.0001 ? d / len : float2(1.0, 0.0);
    float2 perp = float2(-dir.y, dir.x);
    float e = i.shape.x + glow_radius + 1.0;
    float2 p = ((i.id & 1) != 0 ? b + dir * e : a - dir * e) + perp * ((i.id & 2) != 0 ? e : -e);
    VsOut o;
    o.pos = float4(p.x / target.x * 2.0 - 1.0, 1.0 - p.y / target.y * 2.0, 0.0, 1.0);
    o.ends = float4(a, b);
    o.shape = i.shape;
    return o;
}
";

/// Widgets, first pass: the coverage of the line (`r`) and of its glow (`g`) at each pixel,
/// combined with `max` blending into a two channel target, so overlapping segments do not add
/// up.
pub const TRACE_PS: &str = r"
cbuffer Trace : register(b0) { float2 target; float glow_radius; float glow; float4 color; float2 origin; float2 _pad; };
struct VsOut { float4 pos : SV_Position; nointerpolation float4 ends : TEXCOORD0; nointerpolation float2 shape : TEXCOORD1; };
float4 main(VsOut i) : SV_Target
{
    float2 a = i.ends.xy;
    float2 ab = i.ends.zw - a;
    float t = saturate(dot(i.pos.xy - a, ab) / max(dot(ab, ab), 0.000001));
    float d = length(i.pos.xy - (a + ab * t));
    float core = saturate(i.shape.x + 0.5 - d);
    float x = max(d - i.shape.x, 0.0) / max(glow_radius, 0.001);
    float g = glow_radius > 0.0 ? exp(-2.5 * x * x) : 0.0;
    return float4(core, g, 0.0, 0.0) * i.shape.y;
}
";

/// Widgets, second pass: colours the coverage of the first pass (`t0`, read at the pixel minus
/// `origin`) and blends it over the wallpaper (premultiplied alpha). Drawn with the fullscreen
/// triangle in a viewport around what the widget covers.
pub const TRACE_COMPOSITE_PS: &str = r"
cbuffer Trace : register(b0) { float2 target; float glow_radius; float glow; float4 color; float2 origin; float2 _pad; };
Texture2D coverage : register(t0);
float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target
{
    float2 c = coverage.Load(int3(int2(pos.xy - origin), 0)).rg;
    float a = saturate(c.x + (1.0 - c.x) * c.y * glow * 0.7) * color.a;
    return float4(color.rgb * a, a);
}
";

/// Constants of the widget shaders (`cbuffer Trace`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TraceConstants {
    /// Size of the coverage target (the widget's area) in pixels.
    pub target: [f32; 2],
    /// How far the glow reaches beyond the line, in pixels.
    pub glow_radius: f32,
    /// Strength of the glow (0..1).
    pub glow: f32,
    /// Straight RGB and opacity.
    pub color: [f32; 4],
    /// Where the widget's area starts on the surface, in pixels.
    pub origin: [f32; 2],
    /// Padding to a full register.
    pub _pad: [f32; 2],
}

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, size_of};

    use super::*;
    use crate::package::manifest::parse_manifest;

    /// Independent implementation of the HLSL constant buffer packing rules for the types used
    /// in the preamble: scalars/vectors may not straddle a 16-byte register, array elements
    /// start at a register boundary and occupy a full register each (except the last).
    fn hlsl_offsets(fields: &[(&str, usize)]) -> (Vec<usize>, usize) {
        let mut offset = 0usize;
        let mut offsets = Vec::new();
        for (ty, array) in fields {
            let size = match *ty {
                "float" | "uint" | "int" => 4,
                "float2" | "uint2" => 8,
                "float3" | "uint3" => 12,
                "float4" | "uint4" => 16,
                other => panic!("unsupported type {other}"),
            };
            if *array > 0 {
                offset = offset.div_ceil(16) * 16;
                offsets.push(offset);
                offset += 16 * (array - 1) + size;
            } else {
                if offset / 16 != (offset + size - 1) / 16 {
                    offset = offset.div_ceil(16) * 16;
                }
                offsets.push(offset);
                offset += size;
            }
        }
        (offsets, offset.div_ceil(16) * 16)
    }

    #[test]
    fn cbuffer_layout_matches_hlsl_packing() {
        assert_eq!(size_of::<FrameConstants>(), 448);
        assert_eq!(size_of::<FrameConstants>() % 16, 0);
        let decls: Vec<(&str, usize)> = FIELDS.iter().map(|f| (f.ty, f.array)).collect();
        let (offsets, total) = hlsl_offsets(&decls);
        for (f, hlsl) in FIELDS.iter().zip(&offsets) {
            assert_eq!(f.offset, *hlsl, "member {} is at {} in Rust but {} in HLSL", f.name, f.offset, hlsl);
        }
        assert_eq!(total, size_of::<FrameConstants>());
        // Spot checks of the documented offsets (docs/wallpapers.md lists them).
        assert_eq!(offset_of!(FrameConstants, frame), 8);
        assert_eq!(offset_of!(FrameConstants, resolution), 16, "a float2 may not straddle a register");
        assert_eq!(offset_of!(FrameConstants, mouse), 24);
        assert_eq!(offset_of!(FrameConstants, audio_level), 32);
        assert_eq!(offset_of!(FrameConstants, audio_bands), 48);
        assert_eq!(offset_of!(FrameConstants, monitor_index), 112);
        assert_eq!(offset_of!(FrameConstants, aspect), 116);
        assert_eq!(offset_of!(FrameConstants, workspace_index), 120);
        assert_eq!(offset_of!(FrameConstants, workspace_count), 124);
        assert_eq!(offset_of!(FrameConstants, workspace_changed), 128);
        assert_eq!(offset_of!(FrameConstants, local_time), 132);
        assert_eq!(offset_of!(FrameConstants, date), 144, "a uint4 may not straddle a register");
        assert_eq!(offset_of!(FrameConstants, params), 160, "arrays start at a register boundary");
        // The canvas inputs follow the parameters: the documented offsets above did not move.
        assert_eq!(offset_of!(FrameConstants, canvas_rect), 416);
        assert_eq!(offset_of!(FrameConstants, canvas_size), 432);
        // No implicit padding: every byte belongs to a member, so the struct can be copied
        // byte-wise to the GPU.
        let sum: usize = [4, 4, 4, 4, 8, 8, 4, 4, 4, 4, 64, 4, 4, 4, 4, 4, 4, 8, 16, 256, 16, 8, 8].iter().sum();
        assert_eq!(sum, size_of::<FrameConstants>());
    }

    /// Without a desktop canvas the surface is its own canvas (`canvas_uv(uv) == uv`); in the
    /// desktop canvas the view is passed in canvas pixels.
    #[test]
    fn canvas_inputs() {
        let mut c = FrameConstants { resolution: [960.0, 540.0], ..FrameConstants::default() };
        c.set_canvas(None);
        assert_eq!((c.canvas_rect, c.canvas_size), ([0.0, 0.0, 960.0, 540.0], [960.0, 540.0]));
        let canvas = tessera_config::desktop_space::DesktopCanvas::bounding([
            tessera_core::Rect::new(-1920, 0, 1920, 1080),
            tessera_core::Rect::new(0, -200, 2560, 1440),
        ]);
        let view = canvas.view(tessera_core::Rect::new(0, -200, 2560, 1440));
        c.set_canvas(Some(&view));
        assert_eq!((c.canvas_rect, c.canvas_size), ([1920.0, 0.0, 2560.0, 1440.0], [4480.0, 1440.0]));
        let text = preamble(&[], "shader.hlsl");
        for (_, helper) in HELPERS {
            assert!(text.contains(helper), "{helper}");
        }
    }

    #[test]
    fn every_preamble_name_is_a_reserved_parameter_id() {
        let helpers = HELPERS.iter().map(|(name, _)| *name);
        let names = FIELDS.iter().map(|f| f.name).chain(helpers).chain(["samp", "main", "t0", "t1", "t2", "t3"]);
        for name in names {
            assert!(crate::package::manifest::validate_param_id(name).is_err(), "'{name}' is not reserved");
        }
    }

    #[test]
    fn preamble_declares_every_field_in_order() {
        let text = preamble(&[], "shader.hlsl");
        let mut last = 0;
        for f in FIELDS {
            let decl = if f.array > 0 {
                format!("{} {}[{}];", f.ty, f.name, f.array)
            } else {
                format!("{} {};", f.ty, f.name)
            };
            let pos = text.find(&decl).unwrap_or_else(|| panic!("{decl} missing"));
            assert!(pos > last, "{} out of order", f.name);
            last = pos;
        }
        assert!(text.contains("cbuffer Frame : register(b0)"));
        assert!(text.contains("Texture2D t3 : register(t3);"));
        assert!(text.contains("SamplerState samp : register(s0);"));
        assert!(text.ends_with("#line 1 \"shader.hlsl\"\n"));
    }

    /// `docs/wallpapers.md` shows the generated preamble verbatim; this keeps it honest.
    #[test]
    fn documented_preamble_is_current() {
        let docs = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/wallpapers.md"))
            .expect("docs/wallpapers.md");
        let m = parse_manifest("[params.color]\ntype = \"color\"\ndefault = \"#fff\"", "demo").unwrap();
        let generated = preamble(&m.params, "shader.hlsl");
        assert!(
            docs.contains(&format!("```hlsl\n{generated}```")),
            "update the preamble in docs/wallpapers.md to:\n{generated}"
        );
    }

    /// The short canvas names are left out where a shader written before them declares the same
    /// name (it would no longer compile: X3003); shaders that only use them get them.
    #[test]
    fn short_canvas_names_yield_to_own_declarations() {
        let declared = [
            "float2 canvas_uv(float2 uv) { return uv; }",
            "static const float2 canvas_size = float2(4, 3);",
            "float4 main() : SV_Target { float4 canvas_rect = 1; return canvas_rect; }",
            "#define canvas_pos(p) (p)",
            "struct S { float2 canvas_size; };",
            "float f(in float2 canvas_uv) { return canvas_uv.x; }",
        ];
        for (source, name) in
            declared.iter().zip(["canvas_uv", "canvas_size", "canvas_rect", "canvas_pos", "canvas_size", "canvas_uv"])
        {
            assert!(declares(source, name), "{source}");
            assert!(!assemble(&[], "shader.hlsl", source).text.contains(&format!("#define {name} ")), "{source}");
        }
        let used = [
            "float2 c = canvas_uv(uv);",
            "return canvas_size.x / canvas_size.y;",
            "if (canvas_rect.x > 0) return 1; else return canvas_rect.y;",
            "float2 p = (canvas_pos(uv) - 0.5) * canvas_size;",
            "#ifdef canvas_uv\n#endif",
            "// float2 canvas_uv(float2 uv) in a comment\n/* float2 canvas_uv( */ \"float2 canvas_uv\"",
            "float2 my_canvas_uv(float2 uv) { return canvas_uv(uv); }",
            "float é canvas_uv",
        ];
        for source in used {
            assert!(!declares(source, "canvas_uv") && !declares(source, "canvas_size"), "{source}");
            assert!(!declares(source, "canvas_rect") && !declares(source, "canvas_pos"), "{source}");
        }
        let all = assemble(&[], "shader.hlsl", used[0]).text;
        for (short, long, _) in SHORT_NAMES {
            assert!(all.contains(&format!("#define {short} {long}")), "{short}");
        }
        // A parameter of that name (allowed again) takes the place of the short name.
        let m = parse_manifest("[params.canvas_size]\ntype = \"float\"\ndefault = 1", "demo").unwrap();
        let text = assemble(&m.params, "shader.hlsl", "").text;
        assert!(text.contains("#define canvas_size params[0].x") && !text.contains("#define canvas_size tessera"));
        assert!(crate::package::manifest::validate_param_id("tessera_glow").is_err(), "reserved prefix");
    }

    #[test]
    fn param_defines() {
        let m = parse_manifest(
            "[params.speed]\ntype = \"float\"\ndefault = 1\n[params.tint]\ntype = \"color\"\ndefault = \"#fff\"\n\
             [params.count]\ntype = \"int\"\ndefault = 2\n[params.on]\ntype = \"bool\"\ndefault = true\n\
             [params.dir]\ntype = \"vec3\"\ndefault = [0, 0, 1]",
            "demo",
        )
        .unwrap();
        let text = preamble(&m.params, "src/main.hlsl");
        assert!(text.contains("#define speed params[0].x"));
        assert!(text.contains("#define tint params[1]"));
        assert!(text.contains("#define count ((int)params[2].x)"));
        assert!(text.contains("#define on (params[3].x > 0.5)"));
        assert!(text.contains("#define dir params[4].xyz"));
        assert!(text.ends_with("#line 1 \"main.hlsl\"\n"), "only the file name is used");
    }

    #[test]
    fn assembled_line_mapping() {
        let user = "float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target\n{\n    return oops;\n}\n";
        let src = assemble(&[], "shader.hlsl", user);
        let lines: Vec<&str> = src.text.lines().collect();
        assert_eq!(lines[src.preamble_lines - 1], "#line 1 \"shader.hlsl\"");
        assert_eq!(lines[src.preamble_lines], user.lines().next().unwrap(), "user line 1 follows the directive");
        assert!(src.text.contains("main"));

        // An error reported against the assembled source in the user part maps to the user line.
        let abs_line = src.preamble_lines + 3;
        let raw = format!("{PREAMBLE_SOURCE_NAME}({abs_line},12-15): error X3004: undeclared identifier 'oops'\n");
        assert_eq!(
            rewrite_compile_errors(&raw, &src),
            "shader.hlsl(3,12-15): error X3004: undeclared identifier 'oops'"
        );
        // Errors inside the preamble are labelled.
        let raw = format!("{PREAMBLE_SOURCE_NAME}(5,1): error X3003: redefinition of 'time'");
        assert!(rewrite_compile_errors(&raw, &src).starts_with("generated preamble (line 5,1)"));
        // `#line` positions are kept, absolute directories are removed.
        assert_eq!(
            rewrite_compile_errors("C:\\pkgs\\demo\\shader.hlsl(3,12): error X3004: x", &src),
            "shader.hlsl(3,12): error X3004: x"
        );
    }

    #[test]
    fn long_errors_are_truncated() {
        let src = assemble(&[], "shader.hlsl", "");
        let raw: String =
            (0..100).map(|i| format!("shader.hlsl({i},1): warning X3206: implicit truncation\n")).collect();
        let out = rewrite_compile_errors(&raw, &src);
        assert!(out.lines().count() <= MAX_ERROR_LINES + 1);
        assert!(out.ends_with("(further messages omitted)"));
        let huge = "x".repeat(10_000);
        assert!(rewrite_compile_errors(&huge, &src).len() <= MAX_ERROR_BYTES + 4);
    }

    #[test]
    fn fnv_and_cache_keys_are_stable() {
        // Reference values of FNV-1a 64.
        assert_eq!(Fnv1a::default().finish(), 0xcbf2_9ce4_8422_2325);
        assert_eq!(Fnv1a::default().write(b"a").finish(), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(Fnv1a::default().write(b"foobar").finish(), 0x8594_4171_f739_67e8);
        let k = cache_key("src", "ps_5_0", "main", 1);
        assert_eq!(k, cache_key("src", "ps_5_0", "main", 1));
        assert_ne!(k, cache_key("src", "ps_5_0", "main", 2));
        assert_ne!(k, cache_key("src", "vs_5_0", "main", 1));
        assert_ne!(k, cache_key("src ", "ps_5_0", "main", 1));
        assert_ne!(cache_key("ab", "c", "main", 0), cache_key("a", "bc", "main", 0), "fields are delimited");
        assert_eq!(cache_file_name(0xab), "00000000000000ab.cso");
    }

    #[test]
    fn compile_failures_are_remembered_per_source() {
        let mut f = FailureCache::default();
        let (a, b) = (cache_key("a", "ps_5_0", "main", 0), cache_key("b", "ps_5_0", "main", 0));
        assert_eq!(f.get(a), None);
        f.insert(a, "took longer than 30 s".into());
        assert_eq!(f.get(a), Some("took longer than 30 s"));
        assert_eq!(f.get(b), None, "another version of the file is compiled");
        f.insert(a, "error X3004".into());
        assert_eq!(f.get(a), Some("error X3004"), "replaced, not duplicated");
        for key in 0..FAILURE_CACHE_SIZE as u64 {
            f.insert(key, format!("{key}"));
        }
        assert_eq!(f.get(a), None, "the oldest entry is forgotten first");
        assert_eq!(f.get(0), Some("0"));
        assert_eq!(f.entries.len(), FAILURE_CACHE_SIZE);
    }

    #[test]
    fn media_constants() {
        assert_eq!(size_of::<MediaConstants>(), 48);
        let (offsets, size) = hlsl_offsets(&[("float4", 0), ("float4", 0), ("float4", 0)]);
        let rust = [
            offset_of!(MediaConstants, transform),
            offset_of!(MediaConstants, fill),
            offset_of!(MediaConstants, flags),
        ];
        assert_eq!((offsets, size), (rust.to_vec(), 48));
    }

    #[test]
    fn layer_constants() {
        assert_eq!(size_of::<LayerConstants>(), 80);
        assert_eq!(offset_of!(LayerConstants, opacity), 64);
        let (offsets, size) = hlsl_offsets(&[("float4", 4), ("float4", 0)]);
        assert_eq!((offsets, size), (vec![0, 64], 80));
    }

    #[test]
    fn trace_constants() {
        assert_eq!(size_of::<TraceConstants>(), 48);
        let (offsets, size) =
            hlsl_offsets(&[("float2", 0), ("float", 0), ("float", 0), ("float4", 0), ("float2", 0), ("float2", 0)]);
        assert_eq!(size, 48);
        let rust = [
            offset_of!(TraceConstants, target),
            offset_of!(TraceConstants, glow_radius),
            offset_of!(TraceConstants, glow),
            offset_of!(TraceConstants, color),
            offset_of!(TraceConstants, origin),
            offset_of!(TraceConstants, _pad),
        ];
        assert_eq!(offsets, rust);
        // The three widget shaders declare the same constant buffer.
        for source in [TRACE_VS, TRACE_PS, TRACE_COMPOSITE_PS] {
            assert!(source.contains(TRACE_CBUFFER), "{source}");
        }
        // The capsule layout matches the input layout (`TEXCOORD0` float4, `TEXCOORD1` float2).
        assert_eq!(size_of::<crate::widgets::Capsule>(), 24);
        assert_eq!(offset_of!(crate::widgets::Capsule, radius), 16);
    }

    #[test]
    fn downsample_constants() {
        assert_eq!(size_of::<DownsampleConstants>(), 32);
        assert_eq!(offset_of!(DownsampleConstants, footprint), 16);
        let c = DownsampleConstants::new([0.5, 0.0, 0.5, 1.0], 128, 64);
        assert_eq!(c.footprint, [0.5 / 128.0, 1.0 / 64.0]);
        assert_eq!(DownsampleConstants::new([0.0, 0.0, 1.0, 1.0], 0, 0).footprint, [1.0, 1.0], "no division by zero");
    }

    #[test]
    fn capture_constants() {
        assert_eq!(size_of::<CaptureConstants>(), 48);
        assert_eq!(offset_of!(CaptureConstants, row1), 16);
        assert_eq!(offset_of!(CaptureConstants, footprint), 32);
        let c = CaptureConstants::new(crate::capture::rotation_transform(crate::capture::Rotation::Rotate90), 512, 256);
        assert_eq!((c.row0, c.row1), ([0.0, 1.0, 0.0, 0.0], [-1.0, 0.0, 1.0, 0.0]));
        assert_eq!(c.footprint, [1.0 / 512.0, 1.0 / 256.0]);
    }

    #[test]
    fn text_moved_constants() {
        assert_eq!(size_of::<TextMovedConstants>(), 48);
        assert_eq!((offset_of!(TextMovedConstants, row1), offset_of!(TextMovedConstants, fade)), (16, 32));
        let c = TextMovedConstants::new([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]], 1.5);
        assert_eq!((c.row0, c.row1, c.fade), ([1.0, 2.0, 3.0, 0.0], [4.0, 5.0, 6.0, 0.0], [1.0, 0.0, 0.0, 0.0]));
    }

    #[test]
    fn prune_keeps_newest() {
        use std::time::{Duration, SystemTime};
        let t = |s| SystemTime::UNIX_EPOCH + Duration::from_secs(s);
        let e = |name: &str, age, size| CacheEntry { path: name.into(), modified: t(age), size };
        let entries = vec![e("old", 1, 10), e("new", 3, 10), e("mid", 2, 10)];
        assert_eq!(files_to_prune(entries.clone(), 2, 1000), vec![std::path::PathBuf::from("old")]);
        assert_eq!(files_to_prune(entries.clone(), 10, 15), vec![std::path::PathBuf::from("mid"), "old".into()]);
        assert!(files_to_prune(entries, 10, 1000).is_empty());
    }
}
