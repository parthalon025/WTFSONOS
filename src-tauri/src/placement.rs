//! Where the flyout goes: against the taskbar, next to the tray icon. All values are physical
//! pixels, and monitors to the left of or above the main one have negative coordinates.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Area {
    pub fn new(left: f64, top: f64, width: f64, height: f64) -> Self {
        Self { left, top, right: left + width, bottom: top + height }
    }

    pub fn center(&self) -> (f64, f64) {
        ((self.left + self.right) / 2.0, (self.top + self.bottom) / 2.0)
    }

    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Edge {
    Left,
    Top,
    Right,
    Bottom,
}

/// The edge the taskbar is on. `work` is the monitor without the taskbar and other docked bars.
fn taskbar_edge(monitor: &Area, work: &Area, icon: (f64, f64)) -> Edge {
    let (x, y) = icon;
    // Each edge, how much of it is taken, and how far the icon is from it.
    let edges = [
        (Edge::Bottom, monitor.bottom - work.bottom, monitor.bottom - y),
        (Edge::Top, work.top - monitor.top, y - monitor.top),
        (Edge::Right, monitor.right - work.right, monitor.right - x),
        (Edge::Left, work.left - monitor.left, x - monitor.left),
    ];
    // The icon stands on the taskbar, unless it is in the pop-up for hidden icons.
    if let Some(on) = edges.iter().find(|(_, taken, away)| *taken > 0.0 && away <= taken) {
        return on.0;
    }
    let mut taken: Vec<_> = edges.iter().filter(|(_, taken, _)| *taken > 0.0).collect();
    if taken.is_empty() {
        // A taskbar that hides itself takes no space.
        taken = edges.iter().collect();
    }
    let nearest = taken.into_iter().min_by(|a, b| a.2.total_cmp(&b.2));
    nearest.map_or(Edge::Bottom, |edge| edge.0)
}

/// The place of a window of this size next to `icon`, inside `work` with a gap around it. A window
/// that is too large is made smaller.
pub fn beside(icon: &Area, monitor: &Area, work: &Area, size: (f64, f64), gap: f64) -> Area {
    let width = size.0.min(work.right - work.left - 2.0 * gap);
    let height = size.1.min(work.bottom - work.top - 2.0 * gap);
    let (first_x, last_x) = (work.left + gap, work.right - gap - width);
    let (first_y, last_y) = (work.top + gap, work.bottom - gap - height);
    let center = icon.center();
    let along_x = (center.0 - width / 2.0).clamp(first_x, last_x.max(first_x));
    let along_y = (center.1 - height / 2.0).clamp(first_y, last_y.max(first_y));
    let (left, top) = match taskbar_edge(monitor, work, center) {
        Edge::Bottom => (along_x, last_y),
        Edge::Top => (along_x, first_y),
        Edge::Right => (last_x, along_y),
        Edge::Left => (first_x, along_y),
    };
    Area::new(left.round(), top.round(), width.round(), height.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f64, f64) = (400.0, 640.0);
    const GAP: f64 = 12.0;

    /// A 1920 by 1080 monitor at `left`, `top`, with `taken` pixels gone from each edge.
    fn monitor(left: f64, top: f64, taken: [f64; 4]) -> (Area, Area) {
        let whole = Area::new(left, top, 1920.0, 1080.0);
        let work = Area {
            left: whole.left + taken[0],
            top: whole.top + taken[1],
            right: whole.right - taken[2],
            bottom: whole.bottom - taken[3],
        };
        (whole, work)
    }

    fn place(icon: (f64, f64), left: f64, top: f64, taken: [f64; 4]) -> (f64, f64) {
        let (whole, work) = monitor(left, top, taken);
        let icon = Area::new(icon.0 - 12.0, icon.1 - 12.0, 24.0, 24.0);
        let placed = beside(&icon, &whole, &work, SIZE, GAP);
        assert!(work.contains((placed.left, placed.top)), "{placed:?}");
        assert!(placed.right <= work.right && placed.bottom <= work.bottom, "{placed:?}");
        (placed.left, placed.top)
    }

    #[test]
    fn it_stands_against_the_taskbar_on_every_edge() {
        let corner = (1920.0 - 412.0, 1080.0 - 48.0 - 652.0);
        assert_eq!(place((1800.0, 1056.0), 0.0, 0.0, [0.0, 0.0, 0.0, 48.0]), corner);
        assert_eq!(place((1800.0, 24.0), 0.0, 0.0, [0.0, 48.0, 0.0, 0.0]), (1508.0, 60.0));
        assert_eq!(place((24.0, 1000.0), 0.0, 0.0, [48.0, 0.0, 0.0, 0.0]), (60.0, 428.0));
        assert_eq!(place((1896.0, 1000.0), 0.0, 0.0, [0.0, 0.0, 48.0, 0.0]), (1460.0, 428.0));
    }

    #[test]
    fn it_is_centred_on_the_icon_when_there_is_space() {
        let (left, _) = place((900.0, 1056.0), 0.0, 0.0, [0.0, 0.0, 0.0, 48.0]);
        assert_eq!(left, 700.0);
    }

    #[test]
    fn it_works_on_monitors_left_of_and_above_the_main_one() {
        let placed = place((-100.0, 1056.0), -1920.0, 0.0, [0.0, 0.0, 0.0, 48.0]);
        assert_eq!(placed, (-412.0, 380.0));
        let placed = place((1800.0, -24.0), 0.0, -1080.0, [0.0, 0.0, 0.0, 48.0]);
        assert_eq!(placed, (1508.0, -700.0));
    }

    #[test]
    fn a_hidden_icon_and_a_hidden_taskbar_still_give_the_right_edge() {
        // In the pop-up for hidden icons, above the taskbar.
        let placed = place((1700.0, 950.0), 0.0, 0.0, [0.0, 0.0, 0.0, 48.0]);
        assert_eq!(placed, (1500.0, 380.0));
        // Another docked bar does not confuse it.
        let placed = place((1800.0, 1056.0), 0.0, 0.0, [80.0, 0.0, 0.0, 48.0]);
        assert_eq!(placed, (1508.0, 380.0));
        let placed = place((1800.0, 1078.0), 0.0, 0.0, [0.0; 4]);
        assert_eq!(placed, (1508.0, 428.0));
    }

    #[test]
    fn it_shrinks_to_a_small_screen() {
        let whole = Area::new(0.0, 0.0, 800.0, 480.0);
        let work = Area::new(0.0, 0.0, 800.0, 432.0);
        let icon = Area::new(760.0, 440.0, 24.0, 24.0);
        let placed = beside(&icon, &whole, &work, SIZE, GAP);
        assert_eq!(placed, Area::new(388.0, 12.0, 400.0, 408.0));
    }
}
