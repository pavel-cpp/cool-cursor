use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Straight,
    Curve,
    Sine,
    Random,
}

impl Shape {
    pub const ALL: [(Shape, &str, &str); 4] = [
        (Shape::Straight, "straight", "Прямая"),
        (Shape::Curve, "curve", "Кривая"),
        (Shape::Sine, "sine", "Синусоида (длинные прыжки)"),
        (Shape::Random, "random", "Случайная"),
    ];
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub enabled: bool,
    pub shape: Shape,
    pub lines: u8,
    pub thickness: f32,
    pub head: u32,
    pub tail: u32,
    pub glow: bool,
    pub glow_color: u32,
    pub duration_ms: f32,
    pub ease: f32,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: true,
            shape: Shape::Curve,
            lines: 1,
            thickness: 4.0,
            head: 0x8B5CF6,
            tail: 0x8B5CF6,
            glow: true,
            glow_color: 0x8B5CF6,
            duration_ms: 120.0,
            ease: 1.85,
        }
    }
}

impl Config {
    /// Unknown keys and unparsable values keep their defaults.
    pub fn parse(text: &str) -> Config {
        let mut c = Config::default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let Some((key, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            let flag = |old: bool| v.parse().unwrap_or(old);
            let num = |old: f32, lo: f32, hi: f32| match v.parse::<f32>() {
                Ok(n) if n.is_finite() => n.clamp(lo, hi),
                _ => old,
            };
            let color = |old: u32| u32::from_str_radix(v.trim_start_matches('#'), 16).map_or(old, |n| n & 0xFF_FFFF);
            match key.trim() {
                "enabled" => c.enabled = flag(c.enabled),
                "shape" => c.shape = Shape::ALL.iter().find(|s| s.1 == v).map_or(c.shape, |s| s.0),
                "lines" => c.lines = v.parse::<u8>().map_or(c.lines, |n| n.clamp(1, 3)),
                "thickness" => c.thickness = num(c.thickness, 1.0, 50.0),
                "head_color" => c.head = color(c.head),
                "tail_color" => c.tail = color(c.tail),
                "glow" => c.glow = flag(c.glow),
                "glow_color" => c.glow_color = color(c.glow_color),
                "duration_ms" => c.duration_ms = num(c.duration_ms, 20.0, 2000.0),
                "ease" => c.ease = num(c.ease, 1.1, 1.85),
                _ => {}
            }
        }
        c
    }

    pub fn serialize(&self) -> String {
        let shape = Shape::ALL.iter().find(|s| s.0 == self.shape).map_or("curve", |s| s.1);
        format!(
            "# Cursor Trail. Файл перечитывается при следующем движении каретки.\n\
             enabled={}\n\
             # straight | curve | sine | random\nshape={shape}\n\
             # 1..3\nlines={}\n\
             # 1..50\nthickness={}\n\
             head_color=#{:06X}\ntail_color=#{:06X}\nglow={}\nglow_color=#{:06X}\n\
             # длительность движения, мс\nduration_ms={}\n\
             # форма сглаживания, 1.1..1.85\nease={}\n",
            self.enabled,
            self.lines,
            self.thickness,
            self.head,
            self.tail,
            self.glow,
            self.glow_color,
            self.duration_ms,
            self.ease,
        )
    }

    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
        base.join("CursorTrail").join("config.ini")
    }

    pub fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Nothing useful to do on failure: the setting still applies until exit.
        let _ = std::fs::write(path, self.serialize());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let c = Config { shape: Shape::Sine, lines: 3, head: 0x00FF10, thickness: 6.5, glow: false, ..Config::default() };
        assert_eq!(Config::parse(&c.serialize()), c);
    }

    #[test]
    fn bad_values_are_ignored_or_clamped() {
        let c = Config::parse("lines=99\nthickness=NaN\nshape=wat\nhead_color=zz\nease=0");
        assert_eq!(c, Config { lines: 3, ease: 1.1, ..Config::default() });
    }
}
