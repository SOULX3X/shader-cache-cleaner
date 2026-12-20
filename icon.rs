// Supersampled layers and a four-point glint, shared by the PE and the window.
fn sample(x: f32, y: f32) -> Option<[u32; 3]> {
    let dx = ((x - 32.).abs() - 17.).max(0.);
    let dy = ((y - 32.).abs() - 17.).max(0.);
    if dx * dx + dy * dy > 14. * 14. {
        return None;
    }
    let x1 = (x - 30.).abs();
    let spark = ((x - 47.).abs() / 8.).sqrt() + ((y - 16.).abs() / 10.).sqrt();
    if spark < 1.11 {
        return Some([255, 255, 255]);
    }
    if x1 < 19. && (y - 25.).abs() + x1 * 0.50 < 9.6 && spark > 1.38 {
        return Some([255, 255, 255]);
    }
    for (base, shade) in [(43., [210, 231, 255]), (51., [163, 198, 255])] {
        if x1 < 18.5 && (y - base + x1 * 0.5).abs() < 2.35 {
            return Some(shade);
        }
    }
    Some([82, 77, 220])
}

pub fn pixels(n: usize) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let mut c = [0; 3];
            let mut a: u32 = 0;
            for j in 0..4 {
                for i in 0..4 {
                    let pos = |v| (v as f32 + 0.5) * 16. / n as f32;
                    if let Some(rgb) = sample(pos(x * 4 + i), pos(y * 4 + j)) {
                        a += 1;
                        for k in 0..3 {
                            c[k] += rgb[k];
                        }
                    }
                }
            }
            rgba.extend(c.map(|v| (v / a.max(1)) as u8));
            rgba.push((a * 255 / 16) as u8);
        }
    }
    rgba
}

pub fn ico() -> Vec<u8> {
    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let mut output = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    let mut data = Vec::new();
    for n in sizes {
        let offset = 6 + 16 * sizes.len() + data.len();
        let mask = n.div_ceil(32) * 4 * n;
        let bytes = n * n * 4;
        output.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        output.extend(((40 + bytes + mask) as u32).to_le_bytes());
        output.extend((offset as u32).to_le_bytes());
        for word in [40, n, 2 * n, 0x00200001, 0, bytes, 0, 0, 0, 0] {
            data.extend((word as u32).to_le_bytes());
        }
        for row in pixels(n).chunks_exact(n * 4).rev() {
            for p in row.as_chunks::<4>().0 {
                data.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        data.resize(data.len() + mask, 0);
    }
    output.extend(data);
    output
}
