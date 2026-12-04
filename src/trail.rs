//! Port of the plugin's geometry, tuning and renderer. No Win32 in here.
use crate::config::{Config, Shape};
use tiny_skia::*;

const HEAD_DELAY_MS: f32 = 15.0;
const TAIL_DELAY_MS: f32 = 90.0;
const BOW: f32 = 0.18;
const SINE_THRESHOLD_PX: f32 = 100.0;
const SINE_AMPLITUDE_PX: f32 = 5.0;
const SINE_CYCLES_PER_PX: f32 = 1.0 / 60.0;
const SINE_SAMPLES: u32 = 24;
const HALO_EXTRA: f32 = 6.0;
const HALO_ALPHA: u8 = 90;

pub struct Dash {
    from: (f32, f32),
    to: (f32, f32),
    shape: Shape,
    line_height: f32,
    /// Monitor DPI / 96: the pixel constants above are logical pixels.
    scale: f32,
}

pub struct Frame {
    pub x: i32,
    pub y: i32,
    /// Premultiplied pixels in BGRA order, ready for a Windows DIB.
    pub pixels: Pixmap,
}

impl Dash {
    pub fn new(from: (f32, f32), to: (f32, f32), line_height: f32, scale: f32, wanted: Shape, seed: u32) -> Dash {
        let long = (to.0 - from.0).hypot(to.1 - from.1) >= SINE_THRESHOLD_PX * scale;
        let shape = match wanted {
            Shape::Random => [Shape::Straight, Shape::Curve, Shape::Sine][seed as usize % 3],
            other => other,
        };
        let shape = if shape == Shape::Sine && !long { Shape::Curve } else { shape };
        Dash { from, to, shape, line_height, scale }
    }

    pub fn duration_ms(cfg: &Config) -> f32 {
        TAIL_DELAY_MS + cfg.duration_ms
    }

    /// The visible slice of the path between curve parameters `a` (tail) and `b` (head).
    fn ribbon(&self, a: f32, b: f32, offset: f32) -> Option<(Path, Point, Point)> {
        let (dx, dy) = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        let chord = dx.hypot(dy);
        let (px, py) = (-dy / chord, dx / chord);
        let p0 = Point::from_xy(self.from.0 + px * offset, self.from.1 + py * offset);
        let p1 = Point::from_xy(self.to.0 + px * offset, self.to.1 + py * offset);
        let lerp = |t: f32| Point::from_xy(p0.x + (p1.x - p0.x) * t, p0.y + (p1.y - p0.y) * t);
        let mut pb = PathBuilder::new();
        let (tail, head);
        match self.shape {
            Shape::Straight => {
                (tail, head) = (lerp(a), lerp(b));
                pb.move_to(tail.x, tail.y);
                pb.line_to(head.x, head.y);
            }
            Shape::Sine => {
                let wave_scale = chord / self.scale * SINE_CYCLES_PER_PX * std::f32::consts::TAU;
                let at = |t: f32| {
                    let wave = SINE_AMPLITUDE_PX * self.scale * (wave_scale * t).sin();
                    let c = lerp(t);
                    Point::from_xy(c.x + px * wave, c.y + py * wave)
                };
                (tail, head) = (at(a), at(b));
                pb.move_to(tail.x, tail.y);
                for i in 1..=SINE_SAMPLES {
                    let p = at(a + (b - a) * i as f32 / SINE_SAMPLES as f32);
                    pb.line_to(p.x, p.y);
                }
            }
            Shape::Curve | Shape::Random => {
                let cp = Point::from_xy((p0.x + p1.x) / 2.0 - dy * BOW, (p0.y + p1.y) / 2.0 + dx * BOW);
                // Blossom of the quadratic: (t, t) is a point on it, (a, b) the sub-curve control.
                let blossom = |u: f32, v: f32| {
                    let (w0, w1, w2) = ((1.0 - u) * (1.0 - v), (1.0 - u) * v + u * (1.0 - v), u * v);
                    Point::from_xy(w0 * p0.x + w1 * cp.x + w2 * p1.x, w0 * p0.y + w1 * cp.y + w2 * p1.y)
                };
                let sub = blossom(a, b);
                (tail, head) = (blossom(a, a), blossom(b, b));
                pb.move_to(tail.x, tail.y);
                pb.quad_to(sub.x, sub.y, head.x, head.y);
            }
        }
        Some((pb.finish()?, tail, head))
    }

    /// `None` when nothing is visible at this moment.
    pub fn render(&self, cfg: &Config, elapsed_ms: f32) -> Option<Frame> {
        let progress = |delay: f32| ((elapsed_ms - delay) / cfg.duration_ms).clamp(0.0, 1.0);
        let (head_t, tail_t) = (progress(HEAD_DELAY_MS), progress(TAIL_DELAY_MS));
        if head_t - tail_t < 1e-4 {
            return None;
        }
        let (a, b) = (ease(tail_t, cfg.ease), ease(head_t, cfg.ease));
        let offsets: &[f32] = match cfg.lines {
            2 => &[-0.5, 0.5],
            3 => &[-0.5, 0.0, 0.5],
            _ => &[0.0],
        };
        let ribbons: Vec<_> = offsets.iter().filter_map(|o| self.ribbon(a, b, o * self.line_height)).collect();
        if ribbons.is_empty() {
            return None;
        }

        let width = cfg.thickness * self.scale;
        let halo_width = width + HALO_EXTRA * self.scale;
        let pad = if cfg.glow { halo_width } else { width } / 2.0 + 2.0;
        let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (path, ..) in &ribbons {
            let bounds = path.bounds();
            (left, top) = (left.min(bounds.left()), top.min(bounds.top()));
            (right, bottom) = (right.max(bounds.right()), bottom.max(bounds.bottom()));
        }
        let (x, y) = ((left - pad).floor(), (top - pad).floor());
        let (w, h) = ((right + pad - x).ceil(), (bottom + pad - y).ceil());
        // Bogus coordinates from a target app must not turn into a giant allocation.
        if w > 16384.0 || h > 16384.0 {
            return None;
        }
        let mut pixels = Pixmap::new(w as u32, h as u32)?;
        let shift = Transform::from_translate(-x, -y);
        let stroke = |width| Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        for (path, tail, head) in &ribbons {
            let mut paint = Paint { anti_alias: true, ..Paint::default() };
            if cfg.glow {
                paint.shader = Shader::SolidColor(bgra(cfg.glow_color, HALO_ALPHA));
                pixels.stroke_path(path, &paint, &stroke(halo_width), shift, None);
            }
            let long_enough = (head.x - tail.x).hypot(head.y - tail.y) >= 1.0;
            let gradient = (cfg.head != cfg.tail && long_enough)
                .then(|| {
                    let stops = vec![
                        GradientStop::new(0.0, bgra(cfg.tail, 255)),
                        GradientStop::new(1.0, bgra(cfg.head, 255)),
                    ];
                    LinearGradient::new(*tail, *head, stops, SpreadMode::Pad, Transform::identity())
                })
                .flatten();
            paint.shader = gradient.unwrap_or(Shader::SolidColor(bgra(cfg.head, 255)));
            // The gradient is given in screen space and travels with the path through `shift`.
            pixels.stroke_path(path, &paint, &stroke(width), shift, None);
        }
        Some(Frame { x: x as i32, y: y as i32, pixels })
    }
}

/// Red and blue swapped on purpose: tiny-skia writes RGBA, GDI reads BGRA.
fn bgra(rgb: u32, alpha: u8) -> Color {
    let [_, r, g, b] = rgb.to_be_bytes();
    Color::from_rgba8(b, g, r, alpha)
}

fn ease(t: f32, k: f32) -> f32 {
    1.0 - (1.0 - t.powf(1.0 / k)).max(0.0).powf(k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ease_is_monotonic_from_0_to_1() {
        assert_eq!((ease(0.0, 1.85), ease(1.0, 1.85)), (0.0, 1.0));
        assert!((1..=100).all(|i| ease(i as f32 / 100.0, 1.85) >= ease((i - 1) as f32 / 100.0, 1.85)));
    }

    #[test]
    fn every_shape_draws_mid_flight_and_nothing_outside_it() {
        for lines in 1..=3 {
            for (shape, ..) in Shape::ALL {
                let cfg = Config { shape, lines, tail: 0xFF0000, ..Config::default() };
                let dash = Dash::new((-500.0, 100.0), (300.0, 400.0), 20.0, 1.5, shape, 2);
                let frame = dash.render(&cfg, 100.0).expect("visible");
                assert!(frame.pixels.data().chunks(4).any(|p| p[3] > 0));
                assert!(frame.x < 300 && frame.x > -600);
                assert!(dash.render(&cfg, 0.0).is_none());
                assert!(dash.render(&cfg, Dash::duration_ms(&cfg)).is_none());
            }
        }
    }

    #[test]
    fn gradient_runs_from_tail_color_to_head_color() {
        let cfg = Config { head: 0xFF0000, tail: 0x0000FF, glow: false, thickness: 8.0, ..Config::default() };
        let dash = Dash::new((1000.0, 500.0), (1400.0, 500.0), 20.0, 1.0, Shape::Straight, 0);
        let frame = dash.render(&cfg, 100.0).expect("visible");
        let (w, row) = (frame.pixels.width(), frame.pixels.height() / 2);
        let at = |x| frame.pixels.pixel(x, row).unwrap().demultiply();
        // Channels are swapped: .blue() holds red.
        let (tail, head) = (at(8), at(w - 9));
        assert!(head.blue() > head.red(), "head is red");
        assert!(tail.red() > tail.blue(), "tail is blue");
    }

    #[test]
    fn short_sine_becomes_curve() {
        assert_eq!(Dash::new((0.0, 0.0), (10.0, 0.0), 20.0, 1.0, Shape::Sine, 0).shape, Shape::Curve);
    }
}
