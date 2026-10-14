//! The widgets of one bar.
//!
//! Every bar (one per monitor) owns its own [`BarModel`]: the workspaces, layout and title
//! widgets depend on the bar's monitor, and toggling a widget's `alt_format` on one monitor does
//! not affect the other bars.

use tessera_config::BarConfig;

use crate::layout::LayoutItem;
use crate::sources::KindSet;
use crate::widget::{Context, Section, Widget};

/// The widget instances of one bar, in section order (left, centre, right).
#[derive(Debug, Clone, Default)]
pub struct BarModel {
    widgets: Vec<Widget>,
}

impl BarModel {
    /// Builds the widgets referenced by `bar.left`, `bar.center` and `bar.right`. Names that do
    /// not resolve to a widget (rejected by validation) are skipped with a warning. A name may
    /// be placed more than once; every placement is an independent widget.
    #[must_use]
    pub fn new(config: &BarConfig) -> (Self, Vec<String>) {
        let mut widgets = Vec::new();
        let mut warnings = Vec::new();
        for (section, names) in
            [(Section::Left, &config.left), (Section::Center, &config.center), (Section::Right, &config.right)]
        {
            for name in names {
                match config.widget(name) {
                    Some((kind, cfg)) => {
                        let w = Widget::new(name, kind, cfg, section);
                        warnings.extend(w.warnings().iter().cloned());
                        widgets.push(w);
                    }
                    None => warnings.push(format!("unknown bar widget '{name}' ignored")),
                }
            }
        }
        warnings.sort();
        warnings.dedup();
        (Self { widgets }, warnings)
    }

    /// The widgets.
    #[must_use]
    pub fn widgets(&self) -> &[Widget] {
        &self.widgets
    }

    /// A widget by index.
    pub fn widget_mut(&mut self, index: usize) -> Option<&mut Widget> {
        self.widgets.get_mut(index)
    }

    /// Refreshes the widgets whose kind is in `kinds`; returns `true` if any view changed.
    pub fn refresh(&mut self, ctx: &Context<'_>, kinds: KindSet) -> bool {
        self.widgets.iter_mut().filter(|w| kinds.contains(w.kind())).fold(false, |changed, w| w.refresh(ctx) | changed)
    }

    /// Whether a clock of this bar currently shows seconds (`None`: the bar has no clock).
    #[must_use]
    pub fn clock_needs_seconds(&self) -> Option<bool> {
        self.widgets
            .iter()
            .filter(|w| w.kind() == tessera_config::bar::WidgetKind::Clock)
            .map(Widget::needs_seconds)
            .reduce(|a, b| a || b)
    }

    /// Layout items for all visible cells. `measure(widget, cell)` returns the natural and the
    /// minimum width of a cell in DIPs. A widget's `margin` is put before its first and after
    /// its last cell.
    pub fn layout_items(&self, mut measure: impl FnMut(usize, usize) -> (f32, f32)) -> Vec<LayoutItem> {
        let mut items = Vec::new();
        for (wi, w) in self.widgets.iter().enumerate() {
            let margin = w.config().margin.filter(|m| m.is_finite()).unwrap_or(0.0).max(0.0);
            let last = w.view().cells.len().saturating_sub(1);
            for (ci, cell) in w.view().cells.iter().enumerate() {
                let (natural, min) = measure(wi, ci);
                items.push(LayoutItem {
                    widget: wi,
                    cell: ci,
                    section: w.section(),
                    natural,
                    min,
                    shrinkable: cell.shrinkable,
                    lead: if ci == 0 { margin } else { 0.0 },
                    trail: if ci == last { margin } else { 0.0 },
                });
            }
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, TimeZone};
    use tessera_config::bar::{WidgetConfig, WidgetKind};

    use super::*;
    use crate::sources::SystemValues;

    fn ctx(values: &SystemValues) -> Context<'_> {
        Context {
            values,
            state: None,
            monitor: None,
            now: FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap(),
            layout_cycle: &[],
            offline: false,
        }
    }

    #[test]
    fn builds_sections_and_reports_unknown_widgets() {
        let mut cfg = BarConfig {
            left: vec!["clock".into(), "nope".into()],
            center: vec!["sep".into()],
            right: vec!["clock".into()],
            ..BarConfig::default()
        };
        cfg.widgets.insert("sep".into(), WidgetConfig { kind: Some(WidgetKind::Separator), ..Default::default() });
        cfg.widgets.insert("clock".into(), WidgetConfig { format: Some("%Q".into()), ..Default::default() });
        let (mut model, warnings) = BarModel::new(&cfg);
        let sections: Vec<Section> = model.widgets().iter().map(Widget::section).collect();
        assert_eq!(sections, [Section::Left, Section::Center, Section::Right]);
        // The invalid clock format is reported once although the clock is placed twice.
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let values = SystemValues::default();
        assert!(model.refresh(&ctx(&values), KindSet::ALL));
        assert!(!model.refresh(&ctx(&values), KindSet::ALL), "nothing changed");
        let items = model.layout_items(|w, _| (10.0 * (w + 1) as f32, 0.0));
        assert_eq!(items.len(), 3);
        assert_eq!(items[2].natural, 30.0);
    }

    #[test]
    fn refresh_only_touches_the_requested_kinds() {
        let cfg = BarConfig { left: vec!["cpu".into(), "memory".into()], ..BarConfig::default() };
        let (mut model, _) = BarModel::new(&cfg);
        let values = SystemValues { cpu: Some(10.0), ..SystemValues::default() };
        assert!(!model.refresh(&ctx(&values), KindSet::of(WidgetKind::Memory)), "the cpu widget is not refreshed");
        assert!(model.widgets()[0].view().is_hidden());
        assert!(model.refresh(&ctx(&values), KindSet::of(WidgetKind::Cpu)));
        assert!(!model.widgets()[0].view().is_hidden());
        assert!(!model.refresh(&ctx(&values), KindSet::EMPTY));
    }

    #[test]
    fn clock_resolution_follows_the_visible_format() {
        let mut cfg = BarConfig { left: vec!["clock".into()], right: vec!["cpu".into()], ..BarConfig::default() };
        cfg.widgets.insert("clock".into(), WidgetConfig { alt_format: Some("%H:%M:%S".into()), ..Default::default() });
        let (mut model, _) = BarModel::new(&cfg);
        assert_eq!(model.clock_needs_seconds(), Some(false));
        assert!(model.widget_mut(0).unwrap().toggle_alt());
        assert_eq!(model.clock_needs_seconds(), Some(true));
        let (model, _) = BarModel::new(&BarConfig {
            left: vec!["cpu".into()],
            center: vec![],
            right: vec![],
            ..BarConfig::default()
        });
        assert_eq!(model.clock_needs_seconds(), None, "no clock");
    }
}
