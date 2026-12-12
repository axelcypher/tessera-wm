//! A widget's tile as it is drawn: its view for the latest result of its query ([`tile_view`])
//! and its layout ([`tile_layout`]), the same on the wallpaper and in the preview of the settings
//! application, which shows example figures ([`sample`]).

use chrono::{DateTime, Duration, Utc};
use tessera_config::widget::{TILE_SCALE_RANGE, WallpaperWidget, WidgetKind};

use crate::data::{Apps, Backups, Cluster, Disk, Endpoints, Host, Job, Stacks, Storage, TileData};
use crate::layout::{Look, Rgba, TileLayout, body_of, layout_in};
use crate::source::TileResult;
use crate::view::{Levels, TileView, error_view, loading_view, view};

/// The thresholds of a widget (`warn_at`, `critical_at`).
#[must_use]
pub fn levels_of(w: &WallpaperWidget) -> Levels {
    let d = Levels::default();
    let pick = |v: f32, d: f64| if v.is_finite() { f64::from(v.clamp(1.0, 100.0)) } else { d };
    Levels { warn_at: pick(w.warn_at, d.warn_at), critical_at: pick(w.critical_at, d.critical_at) }
}

/// What the tile of `w` shows for `result` (`None`: no answer yet).
#[must_use]
pub fn tile_view(w: &WallpaperWidget, result: Option<&TileResult>, now: DateTime<Utc>) -> TileView {
    let lang = crate::lang_of(w.language);
    let name = w.tile_name();
    match result {
        None => loading_view(w.kind, &name),
        Some(TileResult { data: Ok(data), .. }) => view(data, &name, now, levels_of(w), lang),
        Some(TileResult { data: Err(e), failing_since, .. }) => {
            error_view(w.kind, &name, &e.reason(lang), *failing_since, now, lang)
        }
    }
}

/// How the tile of `w` looks on a monitor with this DPI scale (`dpi_scale`, 1 at 100 %).
#[must_use]
pub fn look_of(w: &WallpaperWidget, dpi_scale: f32) -> Look {
    let (lo, hi) = TILE_SCALE_RANGE;
    let own = if w.scale.is_finite() { w.scale.clamp(lo, hi) } else { 1.0 };
    let dpi = if dpi_scale.is_finite() { dpi_scale.clamp(0.5, 4.0) } else { 1.0 };
    let c = w.color();
    Look {
        scale: dpi * own,
        color: Rgba([c.r, c.g, c.b, c.a]),
        opacity: if w.opacity.is_finite() { w.opacity.clamp(0.0, 1.0) } else { 1.0 },
    }
}

/// The layout of the tile of `w` for `result`, with its own body height.
#[must_use]
pub fn tile_layout(w: &WallpaperWidget, result: Option<&TileResult>, dpi_scale: f32, now: DateTime<Utc>) -> TileLayout {
    tile_layout_in(w, result, dpi_scale, now, 0.0)
}

/// The height of the body of the tile of `w` for `result` at 100 % (see [`crate::layout::body_of`]).
#[must_use]
pub fn tile_body(w: &WallpaperWidget, result: Option<&TileResult>, now: DateTime<Utc>) -> f32 {
    body_of(&tile_view(w, result, now))
}

/// The layout of the tile of `w` for `result` with a body at least `body` pixels high at 100 %:
/// the tallest [`tile_body`] of the tiles it stands with, as the homepage's tiles all stretch to
/// the tallest one.
#[must_use]
pub fn tile_layout_in(
    w: &WallpaperWidget,
    result: Option<&TileResult>,
    dpi_scale: f32,
    now: DateTime<Utc>,
    body: f32,
) -> TileLayout {
    layout_in(&tile_view(w, result, now), &look_of(w, dpi_scale), body)
}

/// Example figures of a kind, for previews (`None`: not a tile).
#[must_use]
pub fn sample(kind: WidgetKind, now: DateTime<Utc>) -> Option<TileData> {
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let disk = |mount: &str, total: f64, free: f64| Disk { mount: mount.to_owned(), space: Storage { total, free } };
    Some(match kind {
        WidgetKind::Kubernetes => TileData::Cluster(Cluster {
            cpu_percent: Some(23.0),
            mem_percent: Some(61.0),
            mem_free: Some(24.6 * GIB),
            nodes: 3,
            nodes_ready: 3,
            longhorn: Some(Storage { total: 1200.0 * GIB, free: 820.0 * GIB }),
            longhorn_asked: true,
        }),
        WidgetKind::Glances => TileData::Host(Host {
            cpu_percent: Some(12.0),
            mem_percent: Some(87.0),
            mem_free: Some(2.1 * GIB),
            disks: vec![disk("/", 100.0 * GIB, 41.0 * GIB), disk("/data", 1000.0 * GIB, 30.0 * GIB)],
        }),
        WidgetKind::CrontabUi => TileData::Jobs(vec![
            Job { at: Some(now + Duration::minutes(42)), name: "certbot renew".to_owned(), problem: false },
            Job { at: Some(now + Duration::hours(5)), name: "restic prune".to_owned(), problem: false },
        ]),
        WidgetKind::BackupUi => TileData::Backups(Backups {
            ok: 11,
            warning: 0,
            overdue: 0,
            nodata: 0,
            last_success: Some(now - Duration::hours(3)),
            last_success_ago: None,
            last_success_text: None,
            fullest_percent: Some(72.0),
            fullest_name: Some("NAS".to_owned()),
            undocumented: 0,
        }),
        WidgetKind::Gatus => TileData::Endpoints(Endpoints {
            up: 41,
            total: 42,
            down: vec!["nextcloud".to_owned()],
            mean_ms: Some(86.0),
        }),
        WidgetKind::ArgoCd => TileData::Apps(Apps { total: 24, synced: 24, healthy: 24, problems: Vec::new() }),
        WidgetKind::Komodo => TileData::Stacks(Stacks { total: 18, running: 17, unhealthy: 0, down: 0, stopped: 1 }),
        WidgetKind::AudioTrace | WidgetKind::Lyrics => return None,
    })
}

#[cfg(test)]
mod tests {
    use tessera_config::widget::TileLanguage;

    use super::*;
    use crate::fetch::{ErrorKind, TileError};
    use crate::layout::Shape;

    fn texts(l: &TileLayout) -> String {
        l.shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text { runs, .. } => Some(runs.iter().map(|r| r.text.as_str()).collect::<String>()),
                Shape::Pair { value, tag, .. } => Some(format!("{} {}", value.text, tag.text)),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn a_tile_shows_loading_figures_or_its_error() {
        let now = Utc::now();
        let w = WallpaperWidget {
            kind: WidgetKind::Komodo,
            url: "https://komodo.example.internal".into(),
            language: TileLanguage::En,
            ..WallpaperWidget::default()
        };
        assert!(
            texts(&tile_layout(&w, None, 1.0, now)).starts_with('…'),
            "{}",
            texts(&tile_layout(&w, None, 1.0, now))
        );
        let ok = TileResult { data: Ok(sample(WidgetKind::Komodo, now).unwrap()), at: now, failing_since: None };
        let shown = texts(&tile_layout(&w, Some(&ok), 1.0, now));
        assert!(shown.contains("17") && shown.contains("Komodo"), "{shown}");
        let failed = TileResult {
            data: Err(TileError { kind: ErrorKind::Refused, detail: "/read: HTTP 401".into(), entry: None }),
            at: now,
            failing_since: Some(now),
        };
        let shown = texts(&tile_layout(&w, Some(&failed), 1.0, now));
        assert!(shown.contains("Error") && shown.contains("access denied") && !shown.contains("401"), "{shown}");
    }

    #[test]
    fn the_look_follows_scale_dpi_and_opacity() {
        let w = WallpaperWidget { kind: WidgetKind::Gatus, scale: 9.0, opacity: 0.5, ..WallpaperWidget::default() };
        let look = look_of(&w, 1.5);
        assert_eq!((look.scale, look.opacity), (1.5 * TILE_SCALE_RANGE.1, 0.5));
        assert_eq!(look.color, crate::layout::TEXT, "the info bar's light text");
        let w = WallpaperWidget { warn_at: f32::NAN, critical_at: 250.0, ..w };
        assert_eq!(levels_of(&w), Levels { warn_at: 85.0, critical_at: 100.0 });
        for kind in WidgetKind::TILES {
            assert!(sample(kind, Utc::now()).is_some(), "{kind:?}");
        }
        assert!(sample(WidgetKind::Lyrics, Utc::now()).is_none());
    }
}
