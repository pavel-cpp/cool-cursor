//! Regenerates assets/icon.ico: `cargo run --example make_icon`.
//! Same drawing as the original plugin icon (two streaks and a caret) on a dark tile.
use tiny_skia::*;

const SIZES: [u32; 7] = [16, 20, 24, 32, 48, 64, 256];

fn draw(size: u32) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).unwrap();
    let ts = Transform::from_scale(size as f32 / 40.0, size as f32 / 40.0);

    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(0x17, 0x12, 0x26, 255);
    pm.fill_path(&rounded(0.0, 0.0, 40.0, 40.0, 9.0), &paint, FillRule::Winding, ts, None);

    paint.shader = LinearGradient::new(
        Point::from_xy(5.0, 20.0),
        Point::from_xy(29.0, 20.0),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0xFF, 0x14, 0x93, 0)),
            GradientStop::new(1.0, Color::from_rgba8(0x8B, 0x5C, 0xF6, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    let stroke = Stroke { width: 4.0, line_cap: LineCap::Round, ..Stroke::default() };
    for (y0, cy, y1) in [(17.0, 13.0, 11.0), (31.0, 29.0, 27.0)] {
        let mut pb = PathBuilder::new();
        pb.move_to(6.0, y0);
        pb.quad_to(18.0, cy, 29.0, y1);
        pm.stroke_path(&pb.finish().unwrap(), &paint, &stroke, ts, None);
    }

    paint.shader = Shader::SolidColor(Color::from_rgba8(0xC4, 0xB5, 0xFD, 255));
    pm.fill_path(&rounded(29.0, 6.0, 5.0, 28.0, 1.5), &paint, FillRule::Winding, ts, None);
    pm.encode_png().unwrap()
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish().unwrap()
}

fn main() {
    let images: Vec<Vec<u8>> = SIZES.iter().map(|&s| draw(s)).collect();
    // ICO container with PNG entries: header, directory, then the blobs.
    let mut ico = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut offset = 6 + 16 * SIZES.len() as u32;
    for (&size, png) in SIZES.iter().zip(&images) {
        let dim = if size == 256 { 0 } else { size as u8 };
        ico.extend([dim, dim, 0, 0, 1, 0, 32, 0]);
        ico.extend((png.len() as u32).to_le_bytes());
        ico.extend(offset.to_le_bytes());
        offset += png.len() as u32;
    }
    images.iter().for_each(|png| ico.extend(png));
    std::fs::create_dir_all("assets").unwrap();
    std::fs::write("assets/icon.ico", ico).unwrap();
    std::fs::write("assets/icon.png", &images[SIZES.len() - 1]).unwrap();
}
