//! Піктограма хабу, намальована кодом: заокруглений квадрат із сіткою 2×2 (SDF + згладжування).

fn rounded_box(x: f32, y: f32, cx: f32, cy: f32, half: f32, r: f32) -> f32 {
    let (dx, dy) = ((x - cx).abs() - half + r, (y - cy).abs() - half + r);
    (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() + dx.max(dy).min(0.0) - r
}

/// RGBA (без премноження), рядки зверху вниз. `accent` — колір фону (активний / ігровий режим).
pub fn draw(n: u32, accent: [u8; 3]) -> Vec<u8> {
    let nf = n as f32;
    let cov = |d: f32| (0.5 - d * nf).clamp(0.0, 1.0);
    let mut px = vec![0u8; (n * n * 4) as usize];
    for j in 0..n {
        for i in 0..n {
            let (x, y) = ((i as f32 + 0.5) / nf, (j as f32 + 0.5) / nf);
            let back = cov(rounded_box(x, y, 0.5, 0.5, 0.47, 0.18));
            let tiles = [(0.33, 0.33), (0.67, 0.33), (0.33, 0.67), (0.67, 0.67)]
                .iter().map(|&(cx, cy)| cov(rounded_box(x, y, cx, cy, 0.12, 0.05))).fold(0.0, f32::max);
            // правий нижній квадрат — прозоріший, як «додатковий модуль»
            let w = if x > 0.5 && y > 0.5 { tiles * 0.55 } else { tiles };
            let a = back.max(w);
            if a > 0.0 {
                let k = ((i + j * n) * 4) as usize;
                let mix = |c: u8| (c as f32 * (1.0 - w) + 255.0 * w).round() as u8;
                px[k..k + 4].copy_from_slice(&[mix(accent[0]), mix(accent[1]), mix(accent[2]), (a * 255.0) as u8]);
            }
        }
    }
    px
}

pub fn png(n: u32, accent: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, n, n);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().expect("png");
        w.write_image_data(&draw(n, accent)).expect("png");
    }
    out
}

/// Файл .ico з кількома розмірами (PNG усередині) — для exe, ярликів та інсталятора.
pub fn ico(sizes: &[u32], accent: [u8; 3]) -> Vec<u8> {
    let pngs: Vec<Vec<u8>> = sizes.iter().map(|&n| png(n, accent)).collect();
    let mut f = Vec::new();
    f.extend_from_slice(&[0, 0, 1, 0]);
    f.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&n, p) in sizes.iter().zip(&pngs) {
        f.push((n % 256) as u8); // 256 записується як 0
        f.push((n % 256) as u8);
        f.extend_from_slice(&[0, 0, 1, 0, 32, 0]);
        f.extend_from_slice(&(p.len() as u32).to_le_bytes());
        f.extend_from_slice(&offset.to_le_bytes());
        offset += p.len() as u32;
    }
    for p in &pngs {
        f.extend_from_slice(p);
    }
    f
}

pub const BLUE: [u8; 3] = [0x5B, 0x5B, 0xF0];
pub const GAME: [u8; 3] = [0x22, 0xA0, 0x55];
