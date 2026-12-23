//! Vẽ biểu tượng khay `VI` và `EN` dạng chữ outline rỗng ruột (không khung viền ngoài, nền trong suốt, nét trắng `#ffffff`),
//! bám chính xác toạ độ vector `<svg>` thiết kế gốc ở mọi kích thước khay (`16`, `22`, `24`, `32 px`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayBadge {
    Vi,
    En,
}

#[cfg(any(target_os = "linux", windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleMode,
    ToggleSnippets,
    OpenSettings,
    Quit,
}

type Pt = (f32, f32);

struct OutlineShape {
    outer: &'static [Pt],
    inner: &'static [Pt],
}

// Toạ độ nguyên bản từ `<svg width="39" height="24" viewBox="0 0 39 24">` (EN).
const EN_VIEW_W: f32 = 38.6182;
const EN_VIEW_H: f32 = 23.8184;

const E_OUTER: &[Pt] = &[
    (16.7012, 5.80371),
    (6.6123, 5.80371),
    (6.6123, 9.00195),
    (15.9453, 9.00195),
    (15.9453, 14.8057),
    (6.6123, 14.8057),
    (6.6123, 18.0146),
    (16.7441, 18.0146),
    (16.7441, 23.8184),
    (0.0, 23.8184),
    (0.0, 0.0),
    (16.7012, 0.0),
];

const E_INNER: &[Pt] = &[
    (1.0, 1.0),
    (1.0, 22.8184),
    (15.7441, 22.8184),
    (15.7441, 19.0146),
    (5.6123, 19.0146),
    (5.6123, 13.8057),
    (14.9453, 13.8057),
    (14.9453, 10.002),
    (5.6123, 10.002),
    (5.6123, 4.80371),
    (15.7012, 4.80371),
    (15.7012, 1.0),
];

const N_OUTER: &[Pt] = &[
    (38.6182, 23.8184),
    (33.1094, 23.8184),
    (24.9814, 12.0586),
    (24.9814, 23.8184),
    (18.3691, 23.8184),
    (18.3691, 0.0),
    (23.9434, 0.0),
    (32.0264, 11.7764),
    (32.0264, 0.0),
    (38.6182, 0.0),
];

const N_INNER: &[Pt] = &[
    (33.0264, 1.0),
    (33.0264, 14.7217),
    (32.835, 14.7217),
    (23.417, 1.0),
    (19.3691, 1.0),
    (19.3691, 22.8184),
    (23.9814, 22.8184),
    (23.9814, 9.08594),
    (24.1416, 9.08594),
    (33.6338, 22.8184),
    (37.6182, 22.8184),
    (37.6182, 1.0),
];

// Toạ độ nguyên bản từ `<svg width="32" height="24" viewBox="0 0 32 24">` (VI).
const VI_VIEW_W: f32 = 31.7588;

const V_OUTER: &[Pt] = &[
    (8.03516, 0.0),
    (12.2637, 13.8525),
    (16.4941, 0.0),
    (24.5293, 0.0),
    (16.7227, 23.1377),
    (16.4922, 23.8184),
    (8.03613, 23.8184),
    (0.0, 0.0),
];

const V_INNER: &[Pt] = &[
    (1.39258, 1.0),
    (8.75391, 22.8184),
    (15.7744, 22.8184),
    (23.1357, 1.0),
    (17.2344, 1.0),
    (12.3545, 16.9805),
    (12.1738, 16.9805),
    (7.29492, 1.0),
];

const I_OUTER: &[Pt] = &[
    (31.7588, 23.8184),
    (24.4854, 23.8184),
    (24.4854, 0.0),
    (31.7588, 0.0),
];

const I_INNER: &[Pt] = &[
    (25.4854, 1.0),
    (25.4854, 22.8184),
    (30.7588, 22.8184),
    (30.7588, 1.0),
];

const SHAPES_EN: [OutlineShape; 2] = [
    OutlineShape { outer: E_OUTER, inner: E_INNER },
    OutlineShape { outer: N_OUTER, inner: N_INNER },
];

const SHAPES_VI: [OutlineShape; 2] = [
    OutlineShape { outer: V_OUTER, inner: V_INNER },
    OutlineShape { outer: I_OUTER, inner: I_INNER },
];

/// Sinh mảng ARGB32 network-order (`[A, R, G, B]`) nền trong suốt, chữ trắng `#ffffff` cho StatusNotifierItem.
pub fn render_argb(size: u32, badge: TrayBadge) -> Vec<u8> {
    let n = size.max(16) as usize;
    let s = n as f32;
    let mut buf = vec![0u8; n * n * 4];

    // Giữ cùng tỷ lệ chiều cao giữa `VI` và `EN` theo khung rộng `EN_VIEW_W` để khi lật `Ctrl+Shift` chữ không nhảy cỡ.
    let usable_w = (s - 0.5).max(15.0);
    let scale = usable_w / EN_VIEW_W;
    let (shapes, glyph_w): (&[OutlineShape], f32) = match badge {
        TrayBadge::Vi => (&SHAPES_VI, VI_VIEW_W),
        TrayBadge::En => (&SHAPES_EN, EN_VIEW_W),
    };

    let ox = (s - glyph_w * scale) * 0.5;
    let oy = (s - EN_VIEW_H * scale) * 0.5;
    // Khi thu về khay 16–22 px, nét 1 đơn vị SVG mỏng < 1 px vật lý ⇒ bù độ sáng theo tỷ lệ để nét trắng luôn sắc rõ.
    let stroke_gain = (1.15 / scale.min(1.0)).min(2.5);

    const SUB: usize = 6;
    let inv_sub = 1.0 / (SUB as f32);
    let inv_samples = 1.0 / ((SUB * SUB) as f32);

    for py in 0..n {
        for px in 0..n {
            let mut hits = 0u32;
            for sy in 0..SUB {
                let wy = (py as f32 + (sy as f32 + 0.5) * inv_sub - oy) / scale;
                if !(-0.5..=EN_VIEW_H + 0.5).contains(&wy) {
                    continue;
                }
                for sx in 0..SUB {
                    let wx = (px as f32 + (sx as f32 + 0.5) * inv_sub - ox) / scale;
                    if shapes.iter().any(|sh| in_outline(wx, wy, sh)) {
                        hits += 1;
                    }
                }
            }
            if hits == 0 {
                continue;
            }
            let cov = (hits as f32 * inv_samples * stroke_gain).clamp(0.0, 1.0);
            let alpha = (cov * 255.0).round() as u8;
            if alpha > 0 {
                let idx = (py * n + px) * 4;
                buf[idx] = alpha;
                buf[idx + 1] = 255;
                buf[idx + 2] = 255;
                buf[idx + 3] = 255;
            }
        }
    }

    buf
}

fn in_outline(x: f32, y: f32, shape: &OutlineShape) -> bool {
    point_in_poly(x, y, shape.outer) && !point_in_poly(x, y, shape.inner)
}

fn point_in_poly(x: f32, y: f32, poly: &[Pt]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let crosses = (yi > y) != (yj > y);
        if crosses {
            let x_int = (xj - xi) * (y - yi) / (yj - yi) + xi;
            if x < x_int {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_svg_outline_letters_with_transparent_bg_and_hollow_cores() {
        for size in [16, 22, 24, 32] {
            let vi = render_argb(size, TrayBadge::Vi);
            let en = render_argb(size, TrayBadge::En);
            let total = (size * size * 4) as usize;
            assert_eq!(vi.len(), total);
            assert_eq!(en.len(), total);
            assert_ne!(vi, en);

            // Góc ngoài `(0, 0)` hoàn toàn trong suốt (không có khung border bao quanh).
            assert_eq!(vi[0], 0);
            assert_eq!(en[0], 0);

            // Mọi điểm có nét vẽ đều là màu trắng thuần `RGB = (255, 255, 255)`.
            for px in vi.as_chunks::<4>().0.iter().chain(en.as_chunks::<4>().0) {
                if px[0] > 0 {
                    assert_eq!((px[1], px[2], px[3]), (255, 255, 255));
                }
            }
            assert!(vi.as_chunks::<4>().0.iter().any(|p| p[0] >= 220));
            assert!(en.as_chunks::<4>().0.iter().any(|p| p[0] >= 220));
        }
    }
}
