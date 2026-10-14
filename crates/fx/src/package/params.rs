//! Resolving parameter values from the manifest defaults and configuration overrides, and
//! packing them into the `params[16]` array of the constant buffer.
//!
//! Precedence (lowest to highest):
//!
//! 1. the manifest `default`,
//! 2. `[wallpaper.params.<name>]` (wallpapers) or `[rgb.effect_params]` (effects),
//! 3. the per-monitor `params` of a `[[wallpaper.monitors]]` entry.
//!
//! Every layer is converted according to the declared type and then clamped to `min`/`max`.
//! Values that cannot be converted (wrong type, non-finite numbers) and unknown ids are ignored
//! and reported as warnings; they never prevent the wallpaper from running.

use std::collections::BTreeMap;

use tessera_config::fx::ParamValue;
use tessera_core::Color;

use super::manifest::{MAX_ABS_VALUE, MAX_PARAMS, ParamSpec, ParamType};

/// The packed parameter array uploaded to the GPU.
pub type PackedParams = [[f32; 4]; MAX_PARAMS];

/// Resolved values in declaration order plus problems found in the overrides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Resolved {
    /// One value per declared parameter.
    pub values: Vec<[f32; 4]>,
    /// Human readable problems (unknown ids, type mismatches, clamped values).
    pub warnings: Vec<String>,
}

impl Resolved {
    /// Packs the values in declaration order; unused slots are zero.
    #[must_use]
    pub fn packed(&self) -> PackedParams {
        let mut out = [[0.0; 4]; MAX_PARAMS];
        for (slot, value) in out.iter_mut().zip(&self.values) {
            *slot = *value;
        }
        out
    }
}

fn finite(x: f64) -> Option<f32> {
    (x.is_finite() && x.abs() <= MAX_ABS_VALUE).then_some(x as f32)
}

/// Converts a configuration value to the declared type.
pub fn convert(ty: ParamType, value: &ParamValue) -> Result<[f32; 4], String> {
    let mut out = [0.0f32; 4];
    match (ty, value) {
        (ParamType::Float | ParamType::Int, ParamValue::Number(n)) => {
            out[0] = finite(*n).ok_or_else(|| format!("{n} is not a finite number"))?;
        }
        (ParamType::Bool, ParamValue::Bool(b)) => out[0] = if *b { 1.0 } else { 0.0 },
        (ParamType::Bool, ParamValue::Number(n)) if *n == 0.0 || *n == 1.0 => out[0] = *n as f32,
        (ParamType::Color, ParamValue::Text(s)) => out = s.parse::<Color>()?.to_f32(),
        (ParamType::Color, ParamValue::List(v)) if v.len() == 3 || v.len() == 4 => {
            out[3] = 1.0;
            for (o, x) in out.iter_mut().zip(v) {
                *o = finite(*x).filter(|x| (0.0..=1.0).contains(x)).ok_or("colour components must be within 0..1")?;
            }
        }
        (ParamType::Vec2 | ParamType::Vec3 | ParamType::Vec4, ParamValue::List(v)) if v.len() == ty.components() => {
            for (o, x) in out.iter_mut().zip(v) {
                *o = finite(*x).ok_or_else(|| format!("{x} is not a finite number"))?;
            }
        }
        _ => {
            return Err(match ty {
                ParamType::Float | ParamType::Int => "expected a number".to_owned(),
                ParamType::Bool => "expected true or false".to_owned(),
                ParamType::Color => "expected \"#rrggbb\" or [r, g, b(, a)]".to_owned(),
                ParamType::Vec2 | ParamType::Vec3 | ParamType::Vec4 => {
                    format!("expected a list of {} numbers", ty.components())
                }
            });
        }
    }
    Ok(out)
}

/// Resolves parameter values. `layers` are applied in order (later layers win); each is a
/// `(origin, values)` pair where `origin` names the configuration key for warnings.
#[must_use]
pub fn resolve(specs: &[ParamSpec], layers: &[(&str, &BTreeMap<String, ParamValue>)]) -> Resolved {
    let mut values: Vec<[f32; 4]> = specs.iter().map(|p| p.default).collect();
    let mut warnings = Vec::new();
    for (origin, layer) in layers {
        for (id, value) in *layer {
            let Some(index) = specs.iter().position(|p| &p.id == id) else {
                warnings.push(format!("{origin}.{id}: unknown parameter (ignored)"));
                continue;
            };
            let spec = &specs[index];
            match convert(spec.ty, value) {
                Ok(v) => {
                    let (clamped, changed) = spec.clamp(v);
                    if changed {
                        warnings.push(format!("{origin}.{id}: value was clamped to the declared range"));
                    }
                    values[index] = clamped;
                }
                Err(e) => warnings.push(format!("{origin}.{id}: {e} (ignored)")),
            }
        }
    }
    Resolved { values, warnings }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::manifest::parse_manifest;

    fn specs() -> Vec<ParamSpec> {
        parse_manifest(
            r##"
            [params.speed]
            type = "float"
            default = 1.0
            min = 0.0
            max = 4.0
            [params.tint]
            type = "color"
            default = "#000000"
            [params.on]
            type = "bool"
            default = false
            [params.dir]
            type = "vec2"
            default = [1, 0]
            min = -1
            max = 1
            [params.steps]
            type = "int"
            default = 4
            min = 1
            max = 10
            "##,
            "demo",
        )
        .unwrap()
        .params
    }

    fn map(entries: &[(&str, ParamValue)]) -> BTreeMap<String, ParamValue> {
        entries.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
    }

    #[test]
    fn defaults_without_overrides() {
        let r = resolve(&specs(), &[]);
        assert_eq!(r.values[0], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(r.values[1], [0.0, 0.0, 0.0, 1.0]);
        assert!(r.warnings.is_empty());
    }

    #[test]
    fn precedence_global_then_monitor() {
        let global = map(&[("speed", ParamValue::Number(2.0)), ("on", ParamValue::Bool(true))]);
        let monitor = map(&[("speed", ParamValue::Number(3.0))]);
        let r = resolve(&specs(), &[("wallpaper.params.demo", &global), ("wallpaper.monitors[0].params", &monitor)]);
        assert_eq!(r.values[0][0], 3.0, "the per-monitor value wins");
        assert_eq!(r.values[2][0], 1.0, "the global value applies where the monitor has none");
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    }

    #[test]
    fn clamping_and_conversion() {
        let layer = map(&[
            ("speed", ParamValue::Number(10.0)),
            ("tint", ParamValue::Text("#ff0000".into())),
            ("dir", ParamValue::List(vec![-5.0, 0.5])),
            ("steps", ParamValue::Number(3.6)),
        ]);
        let r = resolve(&specs(), &[("cfg", &layer)]);
        assert_eq!(r.values[0][0], 4.0);
        assert_eq!(r.values[1], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(r.values[3], [-1.0, 0.5, 0.0, 0.0]);
        assert_eq!(r.values[4][0], 4.0, "ints are rounded");
        assert_eq!(r.warnings.len(), 3, "{:?}", r.warnings);
    }

    #[test]
    fn invalid_overrides_are_ignored_with_warnings() {
        let layer = map(&[
            ("speed", ParamValue::Text("fast".into())),
            ("tint", ParamValue::List(vec![2.0, 0.0, 0.0])),
            ("dir", ParamValue::List(vec![1.0])),
            ("on", ParamValue::Number(0.5)),
            ("nope", ParamValue::Number(1.0)),
            ("steps", ParamValue::Number(f64::NAN)),
        ]);
        let r = resolve(&specs(), &[("cfg", &layer)]);
        assert_eq!(r.values, resolve(&specs(), &[]).values, "nothing changed");
        assert_eq!(r.warnings.len(), 6, "{:?}", r.warnings);
        assert!(r.warnings.iter().any(|w| w.contains("cfg.nope: unknown parameter")));
    }

    #[test]
    fn packing_follows_declaration_order() {
        let layer = map(&[("dir", ParamValue::List(vec![0.25, 0.75]))]);
        let packed = resolve(&specs(), &[("cfg", &layer)]).packed();
        assert_eq!(packed[0], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(packed[3], [0.25, 0.75, 0.0, 0.0]);
        assert_eq!(packed[4], [4.0, 0.0, 0.0, 0.0]);
        assert!(packed[5..].iter().all(|v| *v == [0.0; 4]));
    }

    #[test]
    fn colour_lists_and_bool_numbers() {
        assert_eq!(convert(ParamType::Color, &ParamValue::List(vec![0.5, 0.5, 0.5])).unwrap(), [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(convert(ParamType::Bool, &ParamValue::Number(1.0)).unwrap()[0], 1.0);
        assert!(convert(ParamType::Vec4, &ParamValue::List(vec![1.0, f64::INFINITY, 0.0, 0.0])).is_err());
    }
}
