//! Colours and palettes, as Rezmason defines them: stops given in HSL,
//! interpolated linearly in RGB, flat beyond the first and last stop. The
//! RGB values go to the screen unchanged (no sRGB conversion), as in
//! WebGL.

/// An RGB colour, each channel 0..1.
pub type Rgb = [f32; 3];

/// HSL (each 0..1, hue in turns) to RGB.
pub fn hsl(h: f32, s: f32, l: f32) -> Rgb {
    let hue = |t: f32| {
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    if s == 0.0 {
        return [l, l, l];
    }
    [hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0)]
}

/// One stop of a palette: a colour at a brightness.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stop {
    /// Brightness 0..1 where the colour sits.
    pub at: f32,
    /// The colour.
    pub color: Rgb,
}

/// A brightness-to-colour ramp.
#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    /// Stops in increasing `at`.
    pub stops: Vec<Stop>,
}

impl Palette {
    /// A palette from HSL stops `(at, h, s, l)`.
    pub fn from_hsl(stops: &[(f32, f32, f32, f32)]) -> Palette {
        let mut stops: Vec<Stop> = stops
            .iter()
            .map(|&(at, h, s, l)| Stop {
                at: at.clamp(0.0, 1.0),
                color: hsl(h, s, l),
            })
            .collect();
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        Palette { stops }
    }

    /// A palette from RGB stops `(at, [r, g, b])`, channels 0..1 (for
    /// colours measured on film frames).
    pub fn from_rgb(stops: &[(f32, Rgb)]) -> Palette {
        let mut stops: Vec<Stop> = stops
            .iter()
            .map(|&(at, color)| Stop {
                at: at.clamp(0.0, 1.0),
                color,
            })
            .collect();
        stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        Palette { stops }
    }

    /// The colour at brightness `v` (clamped to 0..1).
    pub fn at(&self, v: f32) -> Rgb {
        let v = v.clamp(0.0, 1.0);
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else {
            return [0.0; 3];
        };
        if v <= first.at {
            return first.color;
        }
        if v >= last.at {
            return last.color;
        }
        for pair in self.stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if v <= b.at {
                let t = if b.at > a.at {
                    (v - a.at) / (b.at - a.at)
                } else {
                    1.0
                };
                return std::array::from_fn(|i| a.color[i] + (b.color[i] - a.color[i]) * t);
            }
        }
        last.color
    }

    /// `n` evenly spaced samples, for a lookup texture.
    pub fn lut(&self, n: usize) -> Vec<Rgb> {
        let n = n.max(2);
        (0..n).map(|i| self.at(i as f32 / (n - 1) as f32)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: Rgb) -> String {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}", b(c[0]), b(c[1]), b(c[2]))
    }

    #[test]
    fn hsl_matches_rezmason_stops() {
        // Classic (2): hue 0.3, saturation 0.9.
        assert_eq!(hex(hsl(0.3, 0.9, 0.0)), "#000000");
        assert_eq!(hex(hsl(0.3, 0.9, 0.2)), "#176105");
        assert_eq!(hex(hsl(0.3, 0.9, 0.7)), "#89F76E");
        assert_eq!(hex(hsl(0.3, 0.9, 0.8)), "#B0FA9E");
        assert_eq!(hex(hsl(0.0, 0.0, 1.0)), "#FFFFFF");
        assert_eq!(hex(hsl(0.0, 1.0, 0.5)), "#FF0000");
    }

    #[test]
    fn palette_is_flat_outside_and_linear_between() {
        let p = Palette::from_hsl(&[(0.2, 0.0, 0.0, 0.0), (0.6, 0.0, 0.0, 1.0)]);
        assert_eq!(p.at(0.0), [0.0; 3]);
        assert_eq!(p.at(1.0), [1.0; 3]);
        assert!((p.at(0.4)[1] - 0.5).abs() < 1e-6);
        let lut = p.lut(256);
        assert_eq!(lut.len(), 256);
        assert!(lut.windows(2).all(|w| w[1][0] >= w[0][0]));
    }
}
