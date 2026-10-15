//! Parsing and validation of `wallpaper.toml` / `effect.toml`.
//!
//! Validation is strict on purpose: unknown fields, out of range values and unsafe paths are
//! errors, so that a typo in a manifest is reported instead of silently ignored. All problems
//! of a manifest are collected so an author sees every mistake at once.
//!
//! This module performs no I/O; file existence checks live in [`super::files`].

use serde::Deserialize;
use tessera_core::Color;

/// Maximum number of parameters (the size of the `params` array in the constant buffer).
pub const MAX_PARAMS: usize = 16;
/// Maximum number of texture slots (`t0`..`t3`).
pub const MAX_TEXTURES: usize = 4;
/// Maximum length of a package name.
pub const MAX_NAME_LEN: usize = 64;
/// Maximum length of a parameter id.
pub const MAX_PARAM_ID_LEN: usize = 32;
/// Upper bound for the `fps` cap of a manifest.
pub const MAX_FPS: u32 = 240;
/// Largest magnitude accepted for numeric parameter values (well inside the `f32` range).
pub const MAX_ABS_VALUE: f64 = 1.0e9;
/// Largest magnitude of `int` parameters (exactly representable as `f32`).
pub const MAX_ABS_INT: i64 = 1 << 24;
/// Default shader file name.
pub const DEFAULT_ENTRY: &str = "shader.hlsl";

/// Parameter ids must not start with this: names of the preamble added after its first version
/// carry it, so they cannot clash with the names of existing shaders.
pub const RESERVED_PREFIX: &str = "tessera_";

/// Identifiers that a parameter must not use because the generated preamble defines them, they
/// are HLSL keywords/types, or they are common HLSL intrinsics (a `#define` would break them).
const RESERVED_IDS: &[&str] = &[
    // Preamble names.
    "time",
    "delta",
    "frame",
    "resolution",
    "mouse",
    "audio_level",
    "audio_bass",
    "audio_mid",
    "audio_treble",
    "audio_bands",
    "audio_band",
    "monitor_index",
    "aspect",
    "workspace_index",
    "workspace_count",
    "workspace_changed",
    "local_time",
    "date",
    "params",
    // The canvas inputs (`tessera_canvas_rect`, ...) are covered by the reserved prefix; their
    // short names stay free for parameters (the preamble then leaves the short name out).
    "samp",
    "main",
    "t0",
    "t1",
    "t2",
    "t3",
    // The parameters of the fixed entry point `main(float4 pos : SV_Position, float2 uv :
    // TEXCOORD0)`: a `#define` would break its signature.
    "pos",
    "uv",
    // Keywords and storage classes.
    "break",
    "case",
    "cbuffer",
    "centroid",
    "class",
    "column_major",
    "compile",
    "const",
    "continue",
    "default",
    "discard",
    "do",
    "else",
    "export",
    "extern",
    "false",
    "for",
    "groupshared",
    "if",
    "in",
    "inline",
    "inout",
    "interface",
    "line",
    "lineadj",
    "linear",
    "matrix",
    "namespace",
    "nointerpolation",
    "noperspective",
    "out",
    "packoffset",
    "pass",
    "pixelshader",
    "point",
    "precise",
    "register",
    "return",
    "row_major",
    "sample",
    "sampler",
    "shared",
    "snorm",
    "static",
    "string",
    "struct",
    "switch",
    "tbuffer",
    "technique",
    "texture",
    "true",
    "typedef",
    "triangle",
    "triangleadj",
    "uniform",
    "unorm",
    "unsigned",
    "vector",
    "vertexshader",
    "void",
    "volatile",
    "while",
    "bool",
    "int",
    "uint",
    "dword",
    "half",
    "float",
    "double",
    "min16float",
    "min10float",
    "min16int",
    "min12int",
    "min16uint",
    // Intrinsics.
    "abs",
    "acos",
    "all",
    "any",
    "asdouble",
    "asfloat",
    "asin",
    "asint",
    "asuint",
    "atan",
    "atan2",
    "ceil",
    "clamp",
    "clip",
    "cos",
    "cosh",
    "countbits",
    "cross",
    "ddx",
    "ddx_coarse",
    "ddx_fine",
    "ddy",
    "ddy_coarse",
    "ddy_fine",
    "degrees",
    "determinant",
    "distance",
    "dot",
    "dst",
    "exp",
    "exp2",
    "faceforward",
    "firstbithigh",
    "firstbitlow",
    "floor",
    "fma",
    "fmod",
    "frac",
    "frexp",
    "fwidth",
    "isfinite",
    "isinf",
    "isnan",
    "ldexp",
    "length",
    "lerp",
    "lit",
    "log",
    "log10",
    "log2",
    "mad",
    "max",
    "min",
    "modf",
    "mul",
    "noise",
    "normalize",
    "pow",
    "radians",
    "rcp",
    "reflect",
    "refract",
    "reversebits",
    "round",
    "rsqrt",
    "saturate",
    "sign",
    "sin",
    "sincos",
    "sinh",
    "smoothstep",
    "sqrt",
    "step",
    "tan",
    "tanh",
    "transpose",
    "trunc",
];

/// Whether a manifest describes a wallpaper or an RGB effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackageKind {
    /// An animated desktop wallpaper (`wallpaper.toml`).
    Wallpaper,
    /// An RGB lighting effect rendered to a small canvas (`effect.toml`).
    Effect,
}

impl PackageKind {
    /// File name of the manifest inside a package directory.
    #[must_use]
    pub const fn manifest_file(self) -> &'static str {
        match self {
            Self::Wallpaper => "wallpaper.toml",
            Self::Effect => "effect.toml",
        }
    }

    /// Name of the directory that contains packages of this kind (`wallpapers`, `effects`).
    #[must_use]
    pub const fn dir_name(self) -> &'static str {
        match self {
            Self::Wallpaper => "wallpapers",
            Self::Effect => "effects",
        }
    }

    /// Human readable name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wallpaper => "wallpaper",
            Self::Effect => "effect",
        }
    }
}

/// The type of a parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    /// A scalar (`params[i].x`).
    Float,
    /// An integer, stored as float (`(int)params[i].x`).
    Int,
    /// A boolean, stored as 0.0/1.0 (`(params[i].x > 0.5)`).
    Bool,
    /// An RGBA colour with components in `0..=1` (`params[i]`).
    Color,
    /// Two floats (`params[i].xy`).
    Vec2,
    /// Three floats (`params[i].xyz`).
    Vec3,
    /// Four floats (`params[i]`).
    Vec4,
}

impl ParamType {
    /// Number of meaningful components.
    #[must_use]
    pub const fn components(self) -> usize {
        match self {
            Self::Float | Self::Int | Self::Bool => 1,
            Self::Vec2 => 2,
            Self::Vec3 => 3,
            Self::Color | Self::Vec4 => 4,
        }
    }

    /// Whether `min`/`max`/`step` are meaningful for this type.
    #[must_use]
    pub const fn has_range(self) -> bool {
        matches!(self, Self::Float | Self::Int | Self::Vec2 | Self::Vec3 | Self::Vec4)
    }

    /// The HLSL expression a parameter of this type expands to, for slot `index`.
    #[must_use]
    pub fn hlsl_expr(self, index: usize) -> String {
        match self {
            Self::Float => format!("params[{index}].x"),
            Self::Int => format!("((int)params[{index}].x)"),
            Self::Bool => format!("(params[{index}].x > 0.5)"),
            Self::Vec2 => format!("params[{index}].xy"),
            Self::Vec3 => format!("params[{index}].xyz"),
            Self::Color | Self::Vec4 => format!("params[{index}]"),
        }
    }

    /// The HLSL type of [`Self::hlsl_expr`].
    #[must_use]
    pub const fn hlsl_type(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Int => "int",
            Self::Bool => "bool",
            Self::Vec2 => "float2",
            Self::Vec3 => "float3",
            Self::Color | Self::Vec4 => "float4",
        }
    }

    /// Lower case name as written in manifests.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Float => "float",
            Self::Int => "int",
            Self::Bool => "bool",
            Self::Color => "color",
            Self::Vec2 => "vec2",
            Self::Vec3 => "vec3",
            Self::Vec4 => "vec4",
        }
    }
}

/// A validated parameter declaration.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSpec {
    /// Identifier, also the name of the generated `#define`.
    pub id: String,
    /// Value type.
    pub ty: ParamType,
    /// Default value (unused components are 0; colours have alpha in `w`).
    pub default: [f32; 4],
    /// Per component lower bound.
    pub min: Option<[f32; 4]>,
    /// Per component upper bound.
    pub max: Option<[f32; 4]>,
    /// Step for user interfaces (sliders).
    pub step: Option<f32>,
    /// Short label for user interfaces.
    pub label: String,
    /// Longer explanation.
    pub description: String,
}

impl ParamSpec {
    /// Clamps a value to `min`/`max` and rounds integers. Returns the value and whether it had
    /// to be changed.
    #[must_use]
    pub fn clamp(&self, mut value: [f32; 4]) -> ([f32; 4], bool) {
        let original = value;
        let n = self.ty.components();
        for (i, v) in value.iter_mut().enumerate() {
            if i >= n {
                *v = 0.0;
                continue;
            }
            if let Some(min) = self.min {
                *v = v.max(min[i]);
            }
            if let Some(max) = self.max {
                *v = v.min(max[i]);
            }
            if self.ty == ParamType::Int {
                *v = v.round();
            }
            if self.ty == ParamType::Bool {
                *v = if *v > 0.5 { 1.0 } else { 0.0 };
            }
            if self.ty == ParamType::Color {
                *v = v.clamp(0.0, 1.0);
            }
        }
        // Unused components of non-colour types are always zero; a difference there is not a
        // clamp the author needs to hear about.
        let changed = original.iter().zip(&value).take(n).any(|(a, b)| (a - b).abs() > f32::EPSILON);
        (value, changed)
    }

    /// The value as JSON in the same shape as written in manifests and the configuration.
    #[must_use]
    pub fn value_json(&self, v: [f32; 4]) -> serde_json::Value {
        use serde_json::json;
        let num = |x: f32| json!(f64::from(x));
        match self.ty {
            ParamType::Float => num(v[0]),
            ParamType::Int => json!(v[0] as i64),
            ParamType::Bool => json!(v[0] > 0.5),
            ParamType::Color => {
                let to = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                json!(Color::rgba(to(v[0]), to(v[1]), to(v[2]), to(v[3])).to_hex())
            }
            ParamType::Vec2 | ParamType::Vec3 | ParamType::Vec4 => {
                json!(v[..self.ty.components()].iter().map(|x| f64::from(*x)).collect::<Vec<_>>())
            }
        }
    }

    /// Description of the declaration for `ListWallpapers` / `ListEffects`.
    #[must_use]
    pub fn to_json(&self) -> serde_json::Value {
        let mut obj = serde_json::Map::new();
        obj.insert("id".into(), self.id.clone().into());
        obj.insert("type".into(), self.ty.as_str().into());
        obj.insert("default".into(), self.value_json(self.default));
        if let Some(min) = self.min {
            obj.insert("min".into(), self.value_json(min));
        }
        if let Some(max) = self.max {
            obj.insert("max".into(), self.value_json(max));
        }
        if let Some(step) = self.step {
            obj.insert("step".into(), f64::from(step).into());
        }
        if !self.label.is_empty() {
            obj.insert("label".into(), self.label.clone().into());
        }
        if !self.description.is_empty() {
            obj.insert("description".into(), self.description.clone().into());
        }
        serde_json::Value::Object(obj)
    }
}

/// A texture bound to one of the slots `t0`..`t3`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureSpec {
    /// Slot index (0..=3).
    pub slot: u32,
    /// Path relative to the package directory, with `/` separators.
    pub path: String,
}

/// A validated manifest.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    /// Package name (equal to the directory name).
    pub name: String,
    /// One line description.
    pub description: String,
    /// Author.
    pub author: String,
    /// Version string (free form, e.g. `1.0.0`).
    pub version: String,
    /// Shader file relative to the package directory, with `/` separators.
    pub entry: String,
    /// The shader reads the `audio_*` inputs (enables loopback capture).
    pub audio: bool,
    /// The shader reads `mouse`.
    pub mouse: bool,
    /// Optional frame rate cap.
    pub fps: Option<u32>,
    /// Parameters in declaration order (= packing order).
    pub params: Vec<ParamSpec>,
    /// Textures sorted by slot.
    pub textures: Vec<TextureSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    name: Option<String>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    version: String,
    entry: Option<String>,
    #[serde(default)]
    audio: bool,
    #[serde(default)]
    mouse: bool,
    fps: Option<i64>,
    #[serde(default)]
    params: toml::Table,
    #[serde(default)]
    textures: toml::Table,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawParam {
    #[serde(rename = "type")]
    ty: ParamType,
    default: toml::Value,
    min: Option<toml::Value>,
    max: Option<toml::Value>,
    step: Option<toml::Value>,
    #[serde(default)]
    label: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTexture {
    path: String,
}

/// Checks a package name: 1–64 characters from `[a-z0-9_-]`, starting with a letter or digit.
pub fn validate_package_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(format!("package name '{name}' must have 1 to {MAX_NAME_LEN} characters"));
    }
    if !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-') {
        return Err(format!("package name '{name}' may only contain a-z, 0-9, '_' and '-'"));
    }
    if !name.as_bytes()[0].is_ascii_alphanumeric() {
        return Err(format!("package name '{name}' must start with a letter or digit"));
    }
    Ok(())
}

/// Checks a parameter id: a lower case HLSL identifier (`[a-z][a-z0-9_]*`, at most 32
/// characters) that does not clash with the preamble, HLSL keywords, types or intrinsics.
pub fn validate_param_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > MAX_PARAM_ID_LEN {
        return Err(format!("must have 1 to {MAX_PARAM_ID_LEN} characters"));
    }
    let bytes = id.as_bytes();
    if !bytes[0].is_ascii_lowercase() {
        return Err("must start with a lower case letter (a-z)".into());
    }
    if !bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_') {
        return Err("may only contain a-z, 0-9 and '_' (it becomes an HLSL #define)".into());
    }
    if RESERVED_IDS.contains(&id) || is_hlsl_vector_type(id) {
        return Err("is reserved (preamble name, HLSL keyword, type or intrinsic)".into());
    }
    if id.starts_with(RESERVED_PREFIX) {
        return Err(format!("is reserved ('{RESERVED_PREFIX}' starts names of the preamble)"));
    }
    Ok(())
}

/// `float2`, `int3x3`, `min16float4`, ... are HLSL types.
fn is_hlsl_vector_type(id: &str) -> bool {
    const BASES: &[&str] = &[
        "float",
        "int",
        "uint",
        "bool",
        "half",
        "double",
        "dword",
        "min16float",
        "min10float",
        "min16int",
        "min12int",
        "min16uint",
    ];
    BASES.iter().any(|base| {
        id.strip_prefix(base).is_some_and(|rest| {
            let b = rest.as_bytes();
            match b {
                [d] => (b'1'..=b'4').contains(d),
                [r, b'x', c] => (b'1'..=b'4').contains(r) && (b'1'..=b'4').contains(c),
                _ => false,
            }
        })
    })
}

/// Checks a path inside a package (shader entry or texture) without touching the file system:
/// relative, `/` or `\` separated, no empty, `.` or `..` components, no drive letters or
/// alternate data streams (`:`), no control characters. Returns the normalized `/` form.
pub fn validate_relative_path(path: &str) -> Result<String, String> {
    if path.is_empty() || path.len() > 255 {
        return Err(format!("path '{path}' must have 1 to 255 characters"));
    }
    if path.chars().any(|c| c.is_control() || c == ':' || matches!(c, '<' | '>' | '"' | '|' | '?' | '*')) {
        return Err(format!("path '{path}' contains a forbidden character"));
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err(format!("path '{path}' must be relative to the package directory"));
    }
    let mut parts = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" => return Err(format!("path '{path}' contains an empty component")),
            "." | ".." => return Err(format!("path '{path}' must stay inside the package directory")),
            p if p.ends_with('.') || p.ends_with(' ') => {
                // Windows silently strips trailing dots and spaces, which would make two
                // different spellings refer to the same file.
                return Err(format!("path '{path}' has a component ending in '.' or ' '"));
            }
            p => parts.push(p),
        }
    }
    Ok(parts.join("/"))
}

fn number(v: &toml::Value) -> Option<f64> {
    match v {
        toml::Value::Integer(i) => Some(*i as f64),
        toml::Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn finite(x: f64, what: &str) -> Result<f32, String> {
    if !x.is_finite() || x.abs() > MAX_ABS_VALUE {
        return Err(format!("{what}: {x} is not a finite number within ±{MAX_ABS_VALUE:e}"));
    }
    Ok(x as f32)
}

/// Parses a value (`default`) of a parameter type from TOML.
fn parse_value(ty: ParamType, v: &toml::Value, what: &str) -> Result<[f32; 4], String> {
    let mut out = [0.0f32; 4];
    match ty {
        ParamType::Float => {
            out[0] = finite(number(v).ok_or_else(|| format!("{what}: expected a number"))?, what)?;
        }
        ParamType::Int => {
            let toml::Value::Integer(i) = v else { return Err(format!("{what}: expected an integer")) };
            if i.abs() > MAX_ABS_INT {
                return Err(format!("{what}: {i} is outside ±{MAX_ABS_INT}"));
            }
            out[0] = *i as f32;
        }
        ParamType::Bool => {
            let toml::Value::Boolean(b) = v else { return Err(format!("{what}: expected true or false")) };
            out[0] = if *b { 1.0 } else { 0.0 };
        }
        ParamType::Color => match v {
            toml::Value::String(s) => {
                out = s.parse::<Color>().map_err(|e| format!("{what}: {e}"))?.to_f32();
            }
            toml::Value::Array(items) if items.len() == 3 || items.len() == 4 => {
                out[3] = 1.0;
                for (i, item) in items.iter().enumerate() {
                    let x = finite(number(item).ok_or_else(|| format!("{what}: expected numbers"))?, what)?;
                    if !(0.0..=1.0).contains(&x) {
                        return Err(format!("{what}: colour components must be within 0..1"));
                    }
                    out[i] = x;
                }
            }
            _ => return Err(format!("{what}: expected \"#rrggbb\" or [r, g, b(, a)] with components in 0..1")),
        },
        ParamType::Vec2 | ParamType::Vec3 | ParamType::Vec4 => {
            let n = ty.components();
            let items = v.as_array().filter(|a| a.len() == n).ok_or_else(|| format!("{what}: expected {n} numbers"))?;
            for (i, item) in items.iter().enumerate() {
                out[i] = finite(number(item).ok_or_else(|| format!("{what}: expected {n} numbers"))?, what)?;
            }
        }
    }
    Ok(out)
}

/// Parses `min`/`max`: a scalar (applied to every component) or one value per component.
fn parse_bound(ty: ParamType, v: &toml::Value, what: &str) -> Result<[f32; 4], String> {
    let n = ty.components();
    if ty == ParamType::Int {
        return parse_value(ty, v, what);
    }
    if let Some(x) = number(v) {
        let x = finite(x, what)?;
        let mut out = [0.0; 4];
        out[..n].fill(x);
        return Ok(out);
    }
    if n > 1 {
        return parse_value(ty, v, what);
    }
    Err(format!("{what}: expected a number"))
}

fn parse_param(id: &str, value: &toml::Value) -> Result<ParamSpec, Vec<String>> {
    let base = format!("params.{id}");
    let mut errors = Vec::new();
    if let Err(e) = validate_param_id(id) {
        errors.push(format!("{base}: parameter id {e}"));
    }
    let raw: RawParam = match value.clone().try_into() {
        Ok(r) => r,
        Err(e) => {
            errors.push(format!("{base}: {}", first_line(&e.to_string())));
            return Err(errors);
        }
    };
    let ty = raw.ty;
    let default = parse_value(ty, &raw.default, &format!("{base}.default")).map_err(|e| errors.push(e)).ok();
    let mut bound = |v: &Option<toml::Value>, key: &str| -> Option<[f32; 4]> {
        let v = v.as_ref()?;
        if !ty.has_range() {
            errors.push(format!("{base}.{key}: not allowed for type {}", ty.as_str()));
            return None;
        }
        parse_bound(ty, v, &format!("{base}.{key}")).map_err(|e| errors.push(e)).ok()
    };
    let min = bound(&raw.min, "min");
    let max = bound(&raw.max, "max");
    let step = match &raw.step {
        None => None,
        Some(_) if !ty.has_range() => {
            errors.push(format!("{base}.step: not allowed for type {}", ty.as_str()));
            None
        }
        Some(v) => match number(v).map(|x| finite(x, &format!("{base}.step"))) {
            Some(Ok(s)) if s > 0.0 => Some(s),
            Some(Err(e)) => {
                errors.push(e);
                None
            }
            _ => {
                errors.push(format!("{base}.step: must be a positive number"));
                None
            }
        },
    };
    let n = ty.components();
    if let (Some(lo), Some(hi)) = (min, max)
        && (0..n).any(|i| lo[i] > hi[i])
    {
        errors.push(format!("{base}: min must not be greater than max"));
    }
    if let Some(d) = default {
        for i in 0..n {
            if min.is_some_and(|lo| d[i] < lo[i]) || max.is_some_and(|hi| d[i] > hi[i]) {
                errors.push(format!("{base}.default: must lie within min..max"));
                break;
            }
        }
    }
    if raw.label.len() > 64 {
        errors.push(format!("{base}.label: at most 64 characters"));
    }
    if raw.description.len() > 1024 {
        errors.push(format!("{base}.description: at most 1024 characters"));
    }
    match default {
        Some(default) if errors.is_empty() => Ok(ParamSpec {
            id: id.to_owned(),
            ty,
            default,
            min,
            max,
            step,
            label: raw.label,
            description: raw.description,
        }),
        _ => Err(errors),
    }
}

fn first_line(s: &str) -> String {
    // toml errors span several lines with a source excerpt; the summary is enough here
    // because the excerpt refers to a re-serialized sub table, not the author's file.
    s.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(s).trim().to_owned()
}

/// Parses and validates a manifest. `dir_name` is the name of the package directory, which the
/// optional `name` field must match.
///
/// Returns every problem found (with the dotted path of the offending field) on failure.
pub fn parse_manifest(text: &str, dir_name: &str) -> Result<Manifest, Vec<String>> {
    let text = text.trim_start_matches('\u{feff}');
    let raw: RawManifest = toml::from_str(text).map_err(|e| vec![e.to_string().trim().to_owned()])?;
    let mut errors = Vec::new();

    if let Err(e) = validate_package_name(dir_name) {
        errors.push(e);
    }
    let name = raw.name.unwrap_or_else(|| dir_name.to_owned());
    if name != dir_name {
        errors.push(format!("name: '{name}' must equal the package directory name '{dir_name}'"));
    }
    for (key, value, max) in
        [("description", &raw.description, 1024), ("author", &raw.author, 256), ("version", &raw.version, 64)]
    {
        if value.len() > max {
            errors.push(format!("{key}: at most {max} characters"));
        }
    }
    let entry = match validate_relative_path(raw.entry.as_deref().unwrap_or(DEFAULT_ENTRY)) {
        Ok(p) => p,
        Err(e) => {
            errors.push(format!("entry: {e}"));
            String::new()
        }
    };
    let fps = match raw.fps {
        None => None,
        Some(f) if (1..=i64::from(MAX_FPS)).contains(&f) => u32::try_from(f).ok(),
        Some(f) => {
            errors.push(format!("fps: {f} must be within 1..={MAX_FPS}"));
            None
        }
    };

    if raw.params.len() > MAX_PARAMS {
        errors.push(format!("params: at most {MAX_PARAMS} parameters are supported, found {}", raw.params.len()));
    }
    let mut params = Vec::with_capacity(raw.params.len());
    // `toml::Table` preserves the declaration order (the `preserve_order` feature is enabled
    // in the workspace), which defines the packing order.
    for (id, value) in &raw.params {
        match parse_param(id, value) {
            Ok(p) => params.push(p),
            Err(e) => errors.extend(e),
        }
    }

    if raw.textures.len() > MAX_TEXTURES {
        errors.push(format!("textures: at most {MAX_TEXTURES} textures are supported"));
    }
    let mut textures = Vec::new();
    for (slot_name, value) in &raw.textures {
        let base = format!("textures.{slot_name}");
        let slot = match slot_name.as_str() {
            "t0" => 0,
            "t1" => 1,
            "t2" => 2,
            "t3" => 3,
            _ => {
                errors.push(format!("{base}: unknown slot (use t0, t1, t2 or t3)"));
                continue;
            }
        };
        let raw_tex: RawTexture = match value.clone().try_into() {
            Ok(t) => t,
            Err(e) => {
                errors.push(format!("{base}: {}", first_line(&e.to_string())));
                continue;
            }
        };
        match validate_relative_path(&raw_tex.path) {
            Ok(path) => {
                let lower = path.to_ascii_lowercase();
                if [".png", ".jpg", ".jpeg"].iter().any(|ext| lower.ends_with(ext)) {
                    textures.push(TextureSpec { slot, path });
                } else {
                    errors.push(format!("{base}.path: only PNG and JPEG images are supported"));
                }
            }
            Err(e) => errors.push(format!("{base}.path: {e}")),
        }
    }
    textures.sort_by_key(|t| t.slot);

    if errors.is_empty() {
        Ok(Manifest {
            name,
            description: raw.description,
            author: raw.author,
            version: raw.version,
            entry,
            audio: raw.audio,
            mouse: raw.mouse,
            fps,
            params,
            textures,
        })
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> Manifest {
        parse_manifest(text, "demo").unwrap_or_else(|e| panic!("{e:#?}"))
    }

    fn err(text: &str) -> String {
        parse_manifest(text, "demo").expect_err("manifest should be rejected").join("\n")
    }

    #[test]
    fn minimal_manifest_uses_defaults() {
        let m = ok("");
        assert_eq!(m.name, "demo");
        assert_eq!(m.entry, "shader.hlsl");
        assert!(!m.audio && !m.mouse);
        assert_eq!(m.fps, None);
        assert!(m.params.is_empty() && m.textures.is_empty());
    }

    #[test]
    fn full_manifest() {
        let m = ok(r##"
            name = "demo"
            description = "A demo"
            author = "me"
            version = "1.2.3"
            entry = "src/main.hlsl"
            audio = true
            mouse = true
            fps = 24

            [params.speed]
            type = "float"
            default = 0.5
            min = 0
            max = 2.0
            step = 0.01
            label = "Speed"

            [params.count]
            type = "int"
            default = 3
            min = 1
            max = 8

            [params.glow]
            type = "bool"
            default = true

            [params.tint]
            type = "color"
            default = "#ff8000"

            [params.offset]
            type = "vec2"
            default = [0.25, -1]
            min = -1
            max = [1, 0]

            [textures.t2]
            path = "img/noise.png"
            [textures.t0]
            path = "a.jpg"
        "##);
        assert_eq!(m.entry, "src/main.hlsl");
        assert_eq!(m.fps, Some(24));
        assert!(m.audio && m.mouse);
        let ids: Vec<&str> = m.params.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["speed", "count", "glow", "tint", "offset"], "declaration order is preserved");
        assert_eq!(m.params[0].default, [0.5, 0.0, 0.0, 0.0]);
        assert_eq!(m.params[0].min, Some([0.0, 0.0, 0.0, 0.0]));
        assert_eq!(m.params[1].default[0], 3.0);
        assert_eq!(m.params[2].default[0], 1.0);
        assert_eq!(m.params[3].default, [1.0, 128.0 / 255.0, 0.0, 1.0]);
        assert_eq!(m.params[4].min, Some([-1.0, -1.0, 0.0, 0.0]), "scalar bounds are broadcast");
        assert_eq!(m.params[4].max, Some([1.0, 0.0, 0.0, 0.0]));
        assert_eq!(
            m.textures,
            vec![TextureSpec { slot: 0, path: "a.jpg".into() }, TextureSpec { slot: 2, path: "img/noise.png".into() }]
        );
    }

    #[test]
    fn unknown_fields_are_rejected() {
        assert!(err("nmae = \"demo\"").contains("unknown field"));
        assert!(err("[params.speed]\ntype = \"float\"\ndefault = 1\nmaxx = 2").contains("unknown field"));
        assert!(err("[textures.t0]\npath = \"a.png\"\nfilter = \"point\"").contains("unknown field"));
        assert!(err("[params.speed]\ntype = \"double\"\ndefault = 1").contains("params.speed"));
    }

    #[test]
    fn name_must_match_directory() {
        assert!(err("name = \"other\"").contains("must equal the package directory name"));
        assert!(parse_manifest("", "Bad Name").is_err());
        assert!(parse_manifest("", "-dash").is_err());
        assert!(parse_manifest("", "ok_name-2").is_ok());
        assert!(parse_manifest("", &"a".repeat(65)).is_err());
    }

    #[test]
    fn path_traversal_is_rejected() {
        for entry in [
            "../x.hlsl",
            "a/../../x.hlsl",
            "..\\x.hlsl",
            "/etc/passwd",
            "\\\\server\\share\\x.hlsl",
            "C:/x.hlsl",
            "C:x.hlsl",
            "shader.hlsl:stream",
            "./shader.hlsl",
            "a//b.hlsl",
            "dir./x.hlsl",
            "",
        ] {
            let text = format!("entry = {}", toml::Value::String(entry.into()));
            assert!(err(&text).contains("entry"), "{entry:?} must be rejected");
        }
        assert!(err("[textures.t0]\npath = \"../secret.png\"").contains("textures.t0.path"));
        assert_eq!(validate_relative_path("a\\b.hlsl").as_deref(), Ok("a/b.hlsl"));
    }

    #[test]
    fn param_limits_and_ranges() {
        let many: String =
            (0..17).map(|i| format!("[params.p{i}]\ntype = \"float\"\ndefault = 0\n")).collect::<String>();
        assert!(err(&many).contains("at most 16"));
        let sixteen: String =
            (0..16).map(|i| format!("[params.p{i}]\ntype = \"float\"\ndefault = 0\n")).collect::<String>();
        assert_eq!(ok(&sixteen).params.len(), 16);

        assert!(err("[params.a]\ntype = \"float\"\ndefault = 3\nmin = 0\nmax = 2").contains("within min..max"));
        assert!(err("[params.a]\ntype = \"float\"\ndefault = 1\nmin = 2\nmax = 1").contains("min must not"));
        assert!(err("[params.a]\ntype = \"float\"\ndefault = nan").contains("finite"));
        assert!(err("[params.a]\ntype = \"float\"\ndefault = inf").contains("finite"));
        assert!(err("[params.a]\ntype = \"float\"\ndefault = 1e300").contains("finite"));
        assert!(err("[params.a]\ntype = \"int\"\ndefault = 1.5").contains("integer"));
        assert!(err("[params.a]\ntype = \"int\"\ndefault = 99999999").contains("outside"));
        assert!(err("[params.a]\ntype = \"bool\"\ndefault = 1").contains("true or false"));
        assert!(err("[params.a]\ntype = \"bool\"\ndefault = true\nmin = 0").contains("not allowed"));
        assert!(err("[params.a]\ntype = \"color\"\ndefault = \"#12\"").contains("invalid colour"));
        assert!(err("[params.a]\ntype = \"color\"\ndefault = [1, 2, 0]").contains("0..1"));
        assert!(err("[params.a]\ntype = \"vec3\"\ndefault = [1, 2]").contains("expected 3 numbers"));
        assert!(err("[params.a]\ntype = \"float\"\ndefault = 1\nstep = 0").contains("positive"));
        assert!(err("[params.a]\ntype = \"float\"").contains("default"));
        assert!(err("fps = 0").contains("fps"));
        assert!(err("fps = 1000").contains("fps"));
        let color = ok("[params.c]\ntype = \"color\"\ndefault = [0.5, 0.25, 1]");
        assert_eq!(color.params[0].default, [0.5, 0.25, 1.0, 1.0]);
    }

    #[test]
    fn param_ids_must_be_safe_identifiers() {
        for bad in ["time", "sin", "float3", "int2x2", "sample", "Speed", "1st", "_x", "my-param", "params"] {
            let text = format!("[params.{}]\ntype = \"float\"\ndefault = 0", toml::Value::String(bad.into()));
            assert!(err(&text).contains("parameter id"), "{bad} must be rejected");
        }
        for good in ["speed", "color_a", "x2", "float_speed", "floats", "time_scale"] {
            assert!(validate_param_id(good).is_ok(), "{good} must be accepted");
        }
    }

    #[test]
    fn texture_slots() {
        assert!(err("[textures.t4]\npath = \"a.png\"").contains("unknown slot"));
        assert!(err("[textures.t0]\npath = \"a.gif\"").contains("PNG and JPEG"));
    }

    #[test]
    fn errors_are_collected() {
        let e = parse_manifest("fps = 0\n[params.time]\ntype = \"float\"\ndefault = 0\n", "demo").unwrap_err();
        assert_eq!(e.len(), 2, "{e:?}");
    }

    #[test]
    fn clamp_and_json() {
        let m = ok(
            "[params.n]\ntype = \"int\"\ndefault = 2\nmin = 0\nmax = 4\n[params.c]\ntype = \"color\"\ndefault = \"#ffffff80\"",
        );
        let n = &m.params[0];
        assert_eq!(n.clamp([7.4, 0.0, 0.0, 0.0]), ([4.0, 0.0, 0.0, 0.0], true));
        assert_eq!(n.clamp([2.6, 0.0, 0.0, 0.0]), ([3.0, 0.0, 0.0, 0.0], true));
        assert_eq!(n.clamp([3.0, 0.0, 0.0, 0.0]), ([3.0, 0.0, 0.0, 0.0], false));
        assert_eq!(n.to_json()["default"], serde_json::json!(2));
        assert_eq!(m.params[1].to_json()["default"], serde_json::json!("#ffffff80"));
    }
}

#[cfg(test)]
mod review_p5 {
    use super::*;

    /// REVIEW P5-N5: `uv` and `pos` are the parameter names of the documented (fixed) entry point
    /// `float4 main(float4 pos : SV_Position, float2 uv : TEXCOORD0)`. A parameter with one of
    /// these ids becomes `#define uv params[0].x` and breaks the signature of every shader
    /// (DXC: "shader.hlsl:1:46: error: expected ')'").
    #[test]
    fn review_entry_point_argument_names_are_reserved() {
        for id in ["uv", "pos"] {
            assert!(validate_param_id(id).is_err(), "parameter id '{id}' is accepted");
        }
    }

    #[test]
    fn scalar_minimum_precision_types_are_reserved() {
        for id in ["min16float", "min10float", "min16int", "min12int", "min16uint", "min16float3"] {
            assert!(validate_param_id(id).is_err(), "parameter id '{id}' is accepted");
        }
        assert!(validate_param_id("position").is_ok() && validate_param_id("uv_scale").is_ok());
    }
}
