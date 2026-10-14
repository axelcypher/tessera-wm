//! Geometric directional navigation.
//!
//! Instead of layout specific index arithmetic, neighbours are found geometrically. This works
//! uniformly for every layout (including custom ones), for floating windows and across monitors.

use crate::geometry::{Direction, Rect};

/// Tolerance in pixels when deciding whether a rectangle lies beyond an edge.
const EDGE_TOLERANCE: i32 = 4;

/// Finds the best candidate in `dir` starting from `origin`.
///
/// `candidates` may contain `None` entries (invisible containers), which are skipped, and the
/// entry at `exclude` (usually the origin itself) is ignored.
#[must_use]
pub fn find_neighbor(
    candidates: &[Option<Rect>],
    origin: Rect,
    exclude: Option<usize>,
    dir: Direction,
) -> Option<usize> {
    let origin_center = origin.center();

    let consider = |strict: bool| -> Option<usize> {
        let mut best: Option<(usize, (bool, i32, i64))> = None;
        for (i, r) in candidates.iter().enumerate() {
            let Some(r) = r else { continue };
            if Some(i) == exclude || r.is_empty() {
                continue;
            }
            let gap = origin.gap_towards(r, dir);
            let beyond = if strict {
                gap >= -EDGE_TOLERANCE
            } else {
                let c = r.center();
                // Overlapping origins (floating windows): the candidate's centre must lie
                // beyond the origin's edge.
                match dir {
                    Direction::Left => c.x < origin.x,
                    Direction::Right => c.x > origin.right(),
                    Direction::Up => c.y < origin.y,
                    Direction::Down => c.y > origin.bottom(),
                }
            };
            if !beyond {
                continue;
            }
            let overlap = origin.perpendicular_overlap(r, dir);
            let c = r.center();
            let perpendicular_distance = match dir.axis() {
                crate::geometry::Axis::X => i64::from((c.y - origin_center.y).abs()),
                crate::geometry::Axis::Y => i64::from((c.x - origin_center.x).abs()),
            };
            // Lower is better: overlapping candidates first, then the closest, then the most aligned.
            let score = (overlap <= 0, gap.max(0), perpendicular_distance);
            if best.as_ref().is_none_or(|(_, s)| score < *s) {
                best = Some((i, score));
            }
        }
        best.map(|(i, _)| i)
    };

    consider(true).or_else(|| consider(false))
}

/// Index of the rectangle that contains `point`, if any.
#[must_use]
pub fn index_at(candidates: &[Option<Rect>], point: crate::geometry::Point) -> Option<usize> {
    candidates.iter().position(|r| r.is_some_and(|r| r.contains(point)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;

    fn grid() -> Vec<Option<Rect>> {
        vec![
            Some(Rect::new(0, 0, 500, 800)),     // 0 left
            Some(Rect::new(500, 0, 500, 400)),   // 1 top right
            Some(Rect::new(500, 400, 250, 400)), // 2 bottom middle
            Some(Rect::new(750, 400, 250, 400)), // 3 bottom right
        ]
    }

    #[test]
    fn neighbors_in_bsp() {
        let g = grid();
        let r = |i: usize| g[i].unwrap();
        assert_eq!(find_neighbor(&g, r(0), Some(0), Direction::Right), Some(1));
        assert_eq!(find_neighbor(&g, r(1), Some(1), Direction::Left), Some(0));
        assert_eq!(find_neighbor(&g, r(1), Some(1), Direction::Down), Some(2));
        assert_eq!(find_neighbor(&g, r(2), Some(2), Direction::Right), Some(3));
        assert_eq!(find_neighbor(&g, r(3), Some(3), Direction::Up), Some(1));
        assert_eq!(find_neighbor(&g, r(2), Some(2), Direction::Left), Some(0));
        assert_eq!(find_neighbor(&g, r(0), Some(0), Direction::Left), None);
        assert_eq!(find_neighbor(&g, r(0), Some(0), Direction::Up), None);
    }

    #[test]
    fn neighbors_with_gaps() {
        let g = vec![Some(Rect::new(10, 10, 480, 780)), Some(Rect::new(510, 10, 480, 780))];
        assert_eq!(find_neighbor(&g, g[0].unwrap(), Some(0), Direction::Right), Some(1));
    }

    #[test]
    fn skips_invisible() {
        let g = vec![Some(Rect::new(0, 0, 100, 100)), None, Some(Rect::new(200, 0, 100, 100))];
        assert_eq!(find_neighbor(&g, g[0].unwrap(), Some(0), Direction::Right), Some(2));
    }

    #[test]
    fn monitors_side_by_side() {
        let monitors = vec![Some(Rect::new(-1920, 0, 1920, 1080)), Some(Rect::new(0, 0, 2560, 1440))];
        assert_eq!(find_neighbor(&monitors, monitors[1].unwrap(), Some(1), Direction::Left), Some(0));
        assert_eq!(find_neighbor(&monitors, monitors[0].unwrap(), Some(0), Direction::Right), Some(1));
        assert_eq!(find_neighbor(&monitors, monitors[0].unwrap(), Some(0), Direction::Up), None);
    }

    #[test]
    fn floating_origin_overlapping() {
        let g = grid();
        // A floating window in the middle of the screen.
        let origin = Rect::new(400, 300, 200, 200);
        assert_eq!(find_neighbor(&g, origin, None, Direction::Left), Some(0));
    }

    #[test]
    fn point_lookup() {
        let g = grid();
        assert_eq!(index_at(&g, Point::new(10, 10)), Some(0));
        assert_eq!(index_at(&g, Point::new(900, 700)), Some(3));
        assert_eq!(index_at(&g, Point::new(5000, 700)), None);
    }
}
