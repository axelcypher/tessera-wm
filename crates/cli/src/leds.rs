//! `tesserac fx devices --leds` and `--positions`: where tessera-fx placed the LEDs of the RGB
//! devices on the canvas, drawn as text, or listed as numbers. tessera-fx computes the positions
//! from the layouts (and from what the devices report: OpenRGB zones, Nanoleaf panels); the
//! `ListDevices` answer carries them per device as `leds: [[x, y], ...]`.

use serde_json::Value;

/// Width of the preview in characters.
pub(crate) const COLUMNS: usize = 64;
/// Height of the preview in lines: the canvas covers a 16:9 wallpaper, and a terminal cell is
/// about twice as tall as it is wide.
pub(crate) const ROWS: usize = 18;

/// The device list without the LED positions (the plain `tesserac fx devices`).
pub(crate) fn without_positions(mut devices: Value) -> Value {
    if let Some(list) = devices.as_array_mut() {
        for device in list {
            if let Some(object) = device.as_object_mut() {
                object.remove("leds");
            }
        }
    }
    devices
}

/// The cell of a canvas position (clamped to the canvas) and whether it lay outside.
fn cell(x: f64, y: f64) -> (usize, usize, bool) {
    let outside = !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y);
    let index = |v: f64, n: usize| ((v.clamp(0.0, 1.0) * n as f64) as usize).min(n - 1);
    (index(x, COLUMNS), index(y, ROWS), outside)
}

fn label(index: usize) -> char {
    u8::try_from(index).ok().filter(|i| *i < 26).map_or('#', |i| char::from(b'A' + i))
}

fn text(device: &Value, key: &str) -> String {
    device[key].as_str().unwrap_or("?").to_owned()
}

/// Draws the LEDs of a `ListDevices` answer on a `COLUMNS` × `ROWS` canvas: every device gets a
/// letter (`A`, `B`, ...; `#` after the 26th), its first LED the lower-case letter, so the
/// direction of a strip shows; a cell with LEDs of several devices shows `*`. A legend follows.
pub(crate) fn preview(devices: &Value) -> String {
    let list = devices.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut grid = vec![vec![' '; COLUMNS]; ROWS];
    let mut legend = Vec::new();
    let mut drawn = 0;
    for device in list {
        let name = text(device, "name");
        let backend = text(device, "backend");
        let Some(leds) = device["leds"].as_array().filter(|l| !l.is_empty()) else {
            let state = text(device, "state");
            legend.push(format!("-  {name} ({backend}): LED positions not known ({state})"));
            continue;
        };
        let letter = label(drawn);
        drawn += 1;
        let mut outside = 0;
        let mut positions = Vec::with_capacity(leds.len());
        for led in leds {
            let (Some(x), Some(y)) = (led[0].as_f64(), led[1].as_f64()) else { continue };
            positions.push((x, y));
        }
        for (i, &(x, y)) in positions.iter().enumerate() {
            let (col, row, off) = cell(x, y);
            outside += usize::from(off);
            let mark = if i == 0 { letter.to_ascii_lowercase() } else { letter };
            let slot = &mut grid[row][col];
            *slot = match *slot {
                ' ' => mark,
                c if c.eq_ignore_ascii_case(&letter) => {
                    if c.is_ascii_lowercase() {
                        c
                    } else {
                        mark
                    }
                }
                _ => '*',
            };
        }
        let plural = if positions.len() == 1 { "" } else { "s" };
        let mut line = format!("{letter}  {name} ({backend}): {} LED{plural}", positions.len());
        if let (Some(first), Some(last)) = (positions.first(), positions.last()) {
            line.push_str(&format!(
                ", first at ({:.3}, {:.3}), last at ({:.3}, {:.3})",
                first.0, first.1, last.0, last.1
            ));
        }
        if outside > 0 {
            line.push_str(&format!("; {outside} outside the canvas (drawn at its edge)"));
        }
        legend.push(line);
    }
    if list.is_empty() {
        return "no RGB devices (is [rgb] enabled in tessera.toml?)".to_owned();
    }
    let border = format!("+{}+", "-".repeat(COLUMNS));
    let mut out = String::from(
        "LED positions on the RGB canvas (x to the right, y down; lower case: the first LED of a device, \
         *: LEDs of several devices)\n",
    );
    out.push_str(&border);
    out.push('\n');
    for row in &grid {
        out.push('|');
        out.extend(row.iter());
        out.push_str("|\n");
    }
    out.push_str(&border);
    for line in legend {
        out.push('\n');
        out.push_str(&line);
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rows(preview: &str) -> Vec<String> {
        preview.lines().skip(2).take(ROWS).map(|l| l.trim_matches('|').to_owned()).collect()
    }

    #[test]
    fn devices_are_drawn_with_their_direction_and_legend() {
        let strip: Vec<[f64; 2]> = (0..8).map(|i| [f64::from(i) / 7.0, 0.0]).collect();
        let devices = json!([
            { "name": "Strip", "backend": "wled", "state": "connected", "led_count": 8, "leds": strip },
            { "name": "Ram", "backend": "openrgb", "state": "connecting", "led_count": null },
            { "name": "Fan", "backend": "openrgb", "state": "connected", "leds": [[0.5, 0.5], [0.5, 0.5], [2.0, 0.5]] },
            { "name": "Lamp", "backend": "govee", "state": "connected", "leds": [[1.0, 0.0]] }
        ]);
        let out = preview(&devices);
        let grid = rows(&out);
        assert_eq!(grid.len(), ROWS);
        assert!(grid.iter().all(|r| r.chars().count() == COLUMNS), "{out}");
        // The strip runs along the top from left to right; its last LED shares the corner
        // with the lamp.
        assert_eq!(grid[0].chars().next(), Some('a'));
        assert_eq!(grid[0].chars().filter(|c| *c == 'A').count(), 6);
        assert_eq!(grid[0].chars().last(), Some('*'));
        // The fan: first LED in the centre, one LED beyond the right edge.
        assert_eq!(grid[ROWS / 2].chars().nth(COLUMNS / 2), Some('b'));
        assert_eq!(grid[ROWS / 2].chars().last(), Some('B'));
        assert!(out.contains("A  Strip (wled): 8 LEDs, first at (0.000, 0.000), last at (1.000, 0.000)"), "{out}");
        assert!(out.contains("-  Ram (openrgb): LED positions not known (connecting)"), "{out}");
        assert!(out.contains("B  Fan (openrgb): 3 LEDs") && out.contains("1 outside the canvas"), "{out}");
        assert!(out.contains("C  Lamp (govee): 1 LED, first at (1.000, 0.000)"), "{out}");
    }

    #[test]
    fn the_plain_list_has_no_positions() {
        let devices = json!([{ "name": "Strip", "leds": [[0.0, 0.0]] }, { "name": "Ram" }]);
        assert_eq!(without_positions(devices), json!([{ "name": "Strip" }, { "name": "Ram" }]));
        assert!(preview(&json!([])).starts_with("no RGB devices"));
        assert_eq!(label(25), 'Z');
        assert_eq!(label(26), '#');
    }
}
