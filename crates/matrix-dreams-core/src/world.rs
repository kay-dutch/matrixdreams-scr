//! The world all screens share: one grid of cells laid over the whole
//! desktop, in logical points (macOS points, Windows device-independent
//! pixels), with y down.
//!
//! Every screen samples the window of this grid it covers, so columns
//! line up between screens stacked one above the other, and anything
//! defined in world coordinates (an effect sweeping across the desktop)
//! appears on every screen it crosses. Cells have one size everywhere, set
//! by the reference screen (the primary display), so a glyph is the same
//! size on every monitor whatever its resolution.

use crate::film::Preset;

/// A rectangle in logical points, desktop coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl Rect {
    /// A rectangle.
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// The centre.
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// The smallest rectangle holding both.
    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = (self.x + self.w).max(other.x + other.w);
        let b = (self.y + self.h).max(other.y + other.h);
        Rect::new(x, y, r - x, b - y)
    }
}

/// Cell size in logical points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// Cell width.
    pub cell_w: f64,
    /// Cell height.
    pub cell_h: f64,
}

impl Grid {
    /// The cell `(column, row)` holding world point `(x, y)`.
    pub fn cell_at(&self, x: f64, y: f64) -> (i32, i32) {
        (
            (x / self.cell_w).floor() as i32,
            (y / self.cell_h).floor() as i32,
        )
    }
}

/// The screens of one desktop, in one coordinate space.
#[derive(Debug, Clone, PartialEq)]
pub struct World {
    /// Every screen that shows the rain, in logical points.
    pub screens: Vec<Rect>,
    /// Index in `screens` of the screen that sets the cell size.
    pub reference: usize,
}

impl World {
    /// One screen of `w × h` points at the origin.
    pub fn single(w: f64, h: f64) -> World {
        World {
            screens: vec![Rect::new(0.0, 0.0, w, h)],
            reference: 0,
        }
    }

    /// The cell size for `preset`: the preset's number of columns across
    /// the reference screen's width (or its height, if that is longer, as
    /// on a portrait screen).
    pub fn grid(&self, preset: &Preset) -> Grid {
        let reference = self
            .screens
            .get(self.reference)
            .or_else(|| self.screens.first())
            .copied()
            .unwrap_or(Rect::new(0.0, 0.0, 1280.0, 720.0));
        let span = reference.w.max(reference.h).max(1.0);
        let cell_w = span / f64::from(preset.columns.max(1.0));
        Grid {
            cell_w,
            cell_h: cell_w * f64::from(preset.glyph_aspect),
        }
    }

    /// The flight's eye (the desktop's centre) and its distance to the
    /// screens (the reference screen's width), in points.
    pub fn eye(&self) -> ([f64; 2], f64) {
        let (x, y) = self.bounds().center();
        let z0 = self
            .screens
            .get(self.reference)
            .or_else(|| self.screens.first())
            .map_or(1280.0, |s| s.w.max(1.0));
        ([x, y], z0)
    }

    /// The centre of the main (reference) screen, in points: where the
    /// showcase's title stands, in front of whoever sits at it (the
    /// desktop's centre can be the gap between two screens).
    pub fn main_centre(&self) -> [f64; 2] {
        let (x, y) = self
            .screens
            .get(self.reference)
            .or_else(|| self.screens.first())
            .map_or_else(|| self.bounds().center(), |s| s.center());
        [x, y]
    }

    /// The bounding box of all screens.
    pub fn bounds(&self) -> Rect {
        self.screens
            .iter()
            .copied()
            .reduce(|a, b| a.union(&b))
            .unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::film::Film;

    #[test]
    fn one_cell_size_for_every_screen() {
        // A laptop with a larger display above it, offset to the left.
        let world = World {
            screens: vec![
                Rect::new(0.0, 0.0, 1512.0, 982.0),
                Rect::new(-500.0, -1440.0, 2560.0, 1440.0),
            ],
            reference: 0,
        };
        let grid = world.grid(&Film::Two.preset());
        assert!((grid.cell_w - 1512.0 / 80.0).abs() < 1e-9);
        assert_eq!(grid.cell_w, grid.cell_h);
        // Columns line up across the seam: the point just above the
        // laptop's top edge is in the same column.
        let (c0, r0) = grid.cell_at(700.0, 0.5);
        let (c1, r1) = grid.cell_at(700.0, -0.5);
        assert_eq!(c0, c1);
        assert_eq!(r0, r1 + 1);
        assert_eq!(world.bounds(), Rect::new(-500.0, -1440.0, 2560.0, 2422.0));
        // Cells take the preset's aspect.
        let preset = Film::One.preset();
        let one = world.grid(&preset);
        assert!((one.cell_h / one.cell_w - f64::from(preset.glyph_aspect)).abs() < 1e-6);
    }
}
