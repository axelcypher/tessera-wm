//! The homelab status tiles (`kubernetes`, `glances`, `crontab-ui`, `backup-ui`, `gatus`,
//! `argocd`, `komodo`), platform independent: when the tile source runs ([`homelab_run`]) and what
//! a tile shows where on its surface ([`TileRequest`]).
//!
//! The source (`tessera-homelab`) fetches every planned query at its `refresh` interval while a
//! surface with a tile is not paused, and the render thread keeps the latest result per query.
//! A tile is rasterized only when what it shows changes (a new result, a new setting, the time
//! it names: once a minute at most) and is drawn from its texture otherwise; a click on a tile
//! with a link opens the link (see the click handling of the UI thread on Windows).

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use tessera_config::widget::WallpaperWidget;
use tessera_homelab::layout::{TileLayout, place};
use tessera_homelab::{TileQuery, TileResult, tile_body, tile_layout_in};

use crate::plan::SurfacePlan;
use crate::widgets::WidgetPlan;

/// The planned queries of the tile source and whether it is paused.
#[derive(Debug, Clone, PartialEq)]
pub struct HomelabRun {
    /// The queries of every enabled tile, each once.
    pub queries: Vec<TileQuery>,
    /// Every surface with a tile is paused (fullscreen, lock, battery, covered, …): nothing is
    /// fetched.
    pub paused: bool,
}

/// Whether a tile is fully transparent: it is neither drawn nor asked. An opacity that is not a
/// number counts as 1 (see `look_of`).
#[must_use]
pub fn hidden(w: &WallpaperWidget) -> bool {
    w.opacity.is_finite() && w.opacity <= 0.0
}

/// How the tile source runs for these surfaces: `None` (it stops) without an enabled, not fully
/// transparent tile with a usable `url` on any of them, paused while every surface with one is
/// paused.
#[must_use]
pub fn homelab_run(surfaces: &[SurfacePlan]) -> Option<HomelabRun> {
    let mut queries: Vec<TileQuery> = Vec::new();
    let mut paused = true;
    for s in surfaces {
        for w in s.widgets.iter().filter(|w| w.widget.enabled && w.widget.is_tile() && !hidden(&w.widget)) {
            let Some(q) = TileQuery::of(&w.widget) else { continue };
            if !queries.contains(&q) {
                queries.push(q);
            }
            paused &= s.paused;
        }
    }
    (!queries.is_empty()).then_some(HomelabRun { queries, paused })
}

/// The latest result of each query.
pub type TileResults = HashMap<TileQuery, TileResult>;

/// A tile laid out on its surface.
#[derive(Debug, Clone, PartialEq)]
pub struct TileRequest {
    /// What it shows, in pixels.
    pub layout: TileLayout,
    /// Its top left corner on the surface (whole pixels).
    pub at: [f32; 2],
    /// The page a click opens.
    pub link: Option<String>,
}

impl TileRequest {
    /// The tile of `plan` for the latest results, with its own body height (`None`: not a tile,
    /// disabled, fully transparent, or without a usable `url`, so that nothing would ever be
    /// fetched for it).
    #[must_use]
    pub fn of(plan: &WidgetPlan, results: &TileResults, now: DateTime<Utc>) -> Option<Self> {
        Self::within(plan, results, now, 0.0)
    }

    /// Like [`Self::of`] with a body at least `body` pixels high at 100 % (the tallest of the
    /// surface's tiles).
    #[must_use]
    pub fn within(plan: &WidgetPlan, results: &TileResults, now: DateTime<Utc>, body: f32) -> Option<Self> {
        let (w, result) = drawn(plan, results)?;
        let layout = tile_layout_in(w, result, plan.scale, now, body);
        let at = place(plan.area, w.position(), w.anchor.fraction(), layout.size);
        Some(Self { layout, at, link: w.tile_link() })
    }

    /// Its rectangle on the surface: `[x, y, width, height]`.
    #[must_use]
    pub fn rect(&self) -> [f32; 4] {
        [self.at[0], self.at[1], self.layout.size[0], self.layout.size[1]]
    }

    /// Whether it has an area (a fully transparent tile has no request at all, see [`Self::of`]).
    #[must_use]
    pub fn visible(&self) -> bool {
        self.layout.size[0] >= 1.0 && self.layout.size[1] >= 1.0
    }
}

/// The widget of `plan` and its latest result when it is a tile that is drawn.
fn drawn<'a>(plan: &'a WidgetPlan, results: &'a TileResults) -> Option<(&'a WallpaperWidget, Option<&'a TileResult>)> {
    let w = &plan.widget;
    if !w.enabled || !w.is_tile() || hidden(w) {
        return None;
    }
    Some((w, results.get(&TileQuery::of(w)?)))
}

/// The tiles of a surface's widgets. Like the tiles of the homepage's info bar they are all as
/// tall as the tallest one: each centres its figures in the tallest body (shared at 100 %, each
/// tile scales it), so that at the same `scale` every rule on the surface has the same length and
/// the names line up.
#[must_use]
pub fn tile_requests(plans: &[WidgetPlan], results: &TileResults, now: DateTime<Utc>) -> Vec<TileRequest> {
    let body =
        plans.iter().filter_map(|p| drawn(p, results)).map(|(w, result)| tile_body(w, result, now)).fold(0.0, f32::max);
    plans.iter().filter_map(|p| TileRequest::within(p, results, now, body)).filter(TileRequest::visible).collect()
}

/// A click: the button went up within this time after it went down …
pub const CLICK_TIME: Duration = Duration::from_millis(600);
/// … and the pointer moved at most this many pixels on either axis (a drag selects icons).
pub const CLICK_SLOP: i32 = 4;
/// The same link is not opened again within this time (a double click opens it once).
pub const REOPEN_AFTER: Duration = Duration::from_millis(1500);

/// Whether the button going down at `down` and up at `up` after `held` is a click.
#[must_use]
pub fn is_click(down: [i32; 2], up: [i32; 2], held: Duration) -> bool {
    held <= CLICK_TIME && (up[0] - down[0]).abs() <= CLICK_SLOP && (up[1] - down[1]).abs() <= CLICK_SLOP
}

/// A tile a click opens: its rectangle in screen pixels (`[x, y, width, height]`) and its link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileHit {
    /// Where it is on the screen.
    pub rect: [i32; 4],
    /// What a click opens.
    pub link: String,
}

/// The tiles with a link of a surface whose top left corner is at `origin` on the screen.
pub fn hits_of(origin: [i32; 2], requests: &[TileRequest]) -> impl Iterator<Item = TileHit> + '_ {
    requests.iter().filter_map(move |r| {
        let link = r.link.clone()?;
        let [x, y, w, h] = r.rect().map(|v| v.round() as i32);
        Some(TileHit { rect: [origin[0] + x, origin[1] + y, w, h], link })
    })
}

/// The link of the tile at screen point `p` (of the topmost tile, the one drawn last).
#[must_use]
pub fn hit_at(hits: &[TileHit], p: [i32; 2]) -> Option<&str> {
    hits.iter()
        .rev()
        .find(|h| {
            p[0] >= h.rect[0] && p[0] < h.rect[0] + h.rect[2] && p[1] >= h.rect[1] && p[1] < h.rect[1] + h.rect[3]
        })
        .map(|h| h.link.as_str())
}

/// Whether a click at a window whose top-level window has this class reached the desktop (the
/// windows that hold the desktop icons and the wallpaper), not a window over it.
#[must_use]
pub fn on_desktop(root_class: &str) -> bool {
    matches!(root_class, "Progman" | "WorkerW")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tessera_config::widget::{TileAnchor, WallpaperWidget, WidgetKind};
    use tessera_homelab::layout::Shape;
    use tessera_homelab::{TileData, sample};

    use super::*;

    fn plan(f: impl FnOnce(&mut WallpaperWidget)) -> WidgetPlan {
        let mut w = WallpaperWidget {
            kind: WidgetKind::Gatus,
            url: "https://gatus.example.internal".into(),
            ..WallpaperWidget::default()
        };
        f(&mut w);
        WidgetPlan { index: 0, monitor: 0, area: [1920.0, 0.0, 1920.0, 1080.0], scale: 1.25, widget: Arc::new(w) }
    }

    fn surface(paused: bool, widgets: Vec<WidgetPlan>) -> SurfacePlan {
        SurfacePlan {
            key: crate::plan::SurfaceKey::Span,
            monitor_index: 0,
            program: None,
            media: None,
            layers: None,
            params: Default::default(),
            fps: 30,
            paused,
            rgb_sample: false,
            workspace: crate::plan::WorkspaceInputs::default(),
            widgets,
            widget_fps: 30,
            widget_audio: true,
            canvas: None,
        }
    }

    #[test]
    fn the_source_runs_for_enabled_tiles_and_pauses_with_their_surfaces() {
        assert_eq!(homelab_run(&[surface(false, vec![plan(|w| w.kind = WidgetKind::Lyrics)])]), None);
        assert_eq!(homelab_run(&[surface(false, vec![plan(|w| w.enabled = false)])]), None);
        assert_eq!(homelab_run(&[surface(false, vec![plan(|w| w.url = "gatus".into())])]), None, "no usable url");
        // The same query on two monitors is fetched once.
        let run = homelab_run(&[surface(true, vec![plan(|_| {})]), surface(false, vec![plan(|_| {})])]).unwrap();
        assert_eq!((run.queries.len(), run.paused), (1, false));
        let run = homelab_run(&[surface(true, vec![plan(|_| {})])]).unwrap();
        assert!(run.paused);
    }

    #[test]
    fn clicks_hit_the_topmost_tile_on_the_desktop() {
        let ms = Duration::from_millis;
        assert!(is_click([10, 10], [13, 6], ms(200)));
        assert!(!is_click([10, 10], [15, 10], ms(200)), "a drag");
        assert!(!is_click([10, 10], [10, 10], ms(900)), "held too long");
        let p = plan(|w| w.position = Some([0.0, 0.0]));
        let mut r = TileRequest::of(&p, &TileResults::new(), Utc::now()).unwrap();
        let mut hits: Vec<TileHit> = hits_of([-1920, 0], std::slice::from_ref(&r)).collect();
        assert_eq!(hits[0].rect[..2], [0, 0], "the second monitor's area starts at 1920 on a surface at -1920");
        r.link = Some("https://other.example.internal".into());
        r.at = [1950.0, 10.0];
        hits.extend(hits_of([-1920, 0], std::slice::from_ref(&r)));
        assert_eq!(hit_at(&hits, [5, 5]), Some("https://gatus.example.internal"));
        assert_eq!(hit_at(&hits, [40, 20]), Some("https://other.example.internal"), "the one drawn last");
        assert_eq!(hit_at(&hits, [5, 2000]), None);
        r.link = None;
        assert_eq!(hits_of([0, 0], std::slice::from_ref(&r)).count(), 0, "no link, nothing to open");
        assert!(on_desktop("WorkerW") && on_desktop("Progman") && !on_desktop("Chrome_WidgetWin_1"));
    }

    /// Like on the homepage, the tiles of a surface are as tall as the tallest one: a host with
    /// three disks makes the Gatus tile beside it as tall, and every rule as long.
    #[test]
    fn the_tiles_of_a_surface_share_the_tallest_body() {
        let now = Utc::now();
        let gatus = plan(|_| {});
        let host = plan(|w| {
            w.kind = WidgetKind::Glances;
            w.url = "http://vm-docker-02.example.internal:61208".into();
        });
        let disk = |m: &str| tessera_homelab::data::Disk {
            mount: m.into(),
            space: tessera_homelab::data::Storage { total: 100.0, free: 40.0 },
        };
        let three = tessera_homelab::data::Host {
            cpu_percent: Some(10.0),
            mem_percent: Some(20.0),
            mem_free: Some(1.0),
            disks: vec![disk("/"), disk("/data"), disk("/srv")],
        };
        let mut results = TileResults::new();
        for (p, data) in [(&gatus, sample(WidgetKind::Gatus, now).unwrap()), (&host, TileData::Host(three))] {
            results
                .insert(TileQuery::of(&p.widget).unwrap(), TileResult { data: Ok(data), at: now, failing_since: None });
        }
        let alone = TileRequest::of(&gatus, &results, now).unwrap();
        let both = tile_requests(&[gatus.clone(), host], &results, now);
        let [g, h] = &both[..] else { panic!("two tiles") };
        assert_eq!(g.layout.size[1], h.layout.size[1], "equally tall");
        assert!(g.layout.size[1] > alone.layout.size[1], "taller than alone");
        let rule = |l: &TileLayout| {
            l.shapes.iter().find_map(|s| if let Shape::Rule { rect, .. } = s { Some(rect[3]) } else { None })
        };
        // 3 rows of 22 and 2 gaps of 2, at 125 %.
        assert_eq!(rule(&h.layout), Some(70.0 * 1.25));
        assert_eq!(tile_requests(&[gatus], &results, now)[0], alone, "alone: its own height");
    }

    #[test]
    fn tiles_are_placed_on_their_monitor() {
        let now = Utc::now();
        let p = plan(|w| {
            w.position = Some([1.0, 1.0]);
            w.anchor = TileAnchor::BottomRight;
        });
        let mut results = TileResults::new();
        let loading = TileRequest::of(&p, &results, now).unwrap();
        let [x, y, w, h] = loading.rect();
        assert_eq!((x + w, y + h), (3840.0, 1080.0), "bottom right corner of the second monitor");
        assert_eq!(w, (136.0f32 * 1.25).round(), "one column of the info bar");
        assert_eq!(loading.link.as_deref(), Some("https://gatus.example.internal"));
        // A result changes what it shows.
        let q = TileQuery::of(&p.widget).unwrap();
        results
            .insert(q, TileResult { data: Ok(sample(WidgetKind::Gatus, now).unwrap()), at: now, failing_since: None });
        assert_ne!(TileRequest::of(&p, &results, now).unwrap().layout, loading.layout);
        // Other widgets and disabled tiles are not tiles.
        let lyrics = plan(|w| w.kind = WidgetKind::Lyrics);
        let off = plan(|w| w.enabled = false);
        assert!(tile_requests(&[lyrics, off], &results, now).is_empty());
        // Nothing is drawn (nor clicked) for a fully transparent tile, or for one without a
        // usable address: it would say "loading" for ever.
        for p in [
            plan(|w| w.opacity = 0.0),
            plan(|w| w.url = "https://gatus.example.internal:99999".into()),
            plan(|w| w.url = "gatus".into()),
        ] {
            assert!(TileRequest::of(&p, &results, now).is_none(), "{:?}", p.widget);
        }
        assert!(TileRequest::of(&plan(|w| w.opacity = f32::NAN), &results, now).is_some(), "NaN counts as 1");
    }
}
