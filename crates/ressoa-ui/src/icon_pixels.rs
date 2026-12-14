//! Desenho do ícone do Ressoa (um ponto e três arcos que se abrem, como o som que ressoa) em RGBA, e a
//! gravação dele num arquivo .ico. Só usa a biblioteca padrão: o `build.rs` inclui este arquivo por
//! `#[path]` para embutir o mesmo ícone no executável, e a janela usa `render` direto.

/// O desenho é definido numa grade de 64 unidades e amostrado em qualquer tamanho.
const GRID: f32 = 64.0;
const CORNER: f32 = 14.0;
const SAMPLES: u32 = 4;
const PANEL: [f32; 3] = [35.0, 39.0, 46.0];
const AMBER: [f32; 3] = [245.0, 165.0, 36.0];

/// Dentro do quadrado de cantos arredondados.
fn in_square(x: f32, y: f32) -> bool {
    let cx = x.clamp(CORNER, GRID - CORNER);
    let cy = y.clamp(CORNER, GRID - CORNER);
    (x - cx).powi(2) + (y - cy).powi(2) <= CORNER * CORNER
}

/// Intensidade do âmbar no ponto: ponto central cheio e arcos de ±52 graus que perdem força para fora.
fn amber(x: f32, y: f32) -> f32 {
    let (dx, dy) = (x - 17.0, y - 32.0);
    let d = (dx * dx + dy * dy).sqrt();
    if d <= 4.5 {
        return 1.0;
    }
    if dy.atan2(dx).abs() >= 0.9 {
        return 0.0;
    }
    [(14.0, 1.0), (24.0, 0.75), (34.0, 0.5)]
        .iter()
        .filter(|(radius, _)| (d - radius).abs() <= 2.2)
        .map(|&(_, strength)| strength)
        .fold(0.0, f32::max)
}

fn pixel(px: u32, py: u32, size: u32) -> [u8; 4] {
    let scale = GRID / size as f32;
    let (mut inside, mut mix) = (0_u32, 0.0_f32);
    for sy in 0..SAMPLES {
        for sx in 0..SAMPLES {
            let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * scale;
            let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * scale;
            if in_square(x, y) {
                inside += 1;
                mix += amber(x, y);
            }
        }
    }
    let samples = (SAMPLES * SAMPLES) as f32;
    let mix = if inside == 0 {
        0.0
    } else {
        mix / inside as f32
    };
    let rgb = [0, 1, 2].map(|i| (PANEL[i] + (AMBER[i] - PANEL[i]) * mix).round() as u8);
    [
        rgb[0],
        rgb[1],
        rgb[2],
        (inside as f32 / samples * 255.0).round() as u8,
    ]
}

/// Imagem RGBA (linhas de cima para baixo) de `size` x `size` pixels.
pub fn render(size: u32) -> Vec<u8> {
    (0..size)
        .flat_map(|y| (0..size).flat_map(move |x| pixel(x, y, size)))
        .collect()
}

fn dib(size: u32) -> Vec<u8> {
    let and_row = size.div_ceil(32) * 4;
    let image_bytes = size * size * 4 + and_row * size;
    let mut out = Vec::with_capacity(40 + image_bytes as usize);
    out.extend_from_slice(&40_u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&(2 * size as i32).to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&32_u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&image_bytes.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    let rgba = render(size);
    let row_len = size as usize * 4;
    for row in (0..size as usize).rev() {
        let (pixels, _) = rgba[row * row_len..][..row_len].as_chunks::<4>();
        for [r, g, b, a] in pixels {
            out.extend_from_slice(&[*b, *g, *r, *a]);
        }
    }
    out.resize(out.len() + (and_row * size) as usize, 0);
    out
}

/// Arquivo .ico com uma imagem (BMP de 32 bits com alfa) por tamanho; cada tamanho até 255.
// Usada só pelo `build.rs`, que inclui este módulo.
#[allow(dead_code)]
pub fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| dib(s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, image) in sizes.iter().zip(&images) {
        out.extend_from_slice(&[size as u8, size as u8, 0, 0]);
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&32_u16.to_le_bytes());
        out.extend_from_slice(&(image.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    images.iter().for_each(|image| out.extend_from_slice(image));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(rgba: &[u8], size: u32, x: u32, y: u32) -> &[u8] {
        &rgba[((y * size + x) * 4) as usize..][..4]
    }

    #[test]
    fn render_has_transparent_corners_and_amber_dot() {
        let rgba = render(64);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert_eq!(at(&rgba, 64, 0, 0)[3], 0, "canto transparente");
        assert_eq!(at(&rgba, 64, 17, 32)[3], 255);
        assert!(at(&rgba, 64, 17, 32)[0] > 200, "ponto central em âmbar");
    }

    #[test]
    fn small_sizes_keep_the_dot_visible() {
        let rgba = render(16);
        assert!(at(&rgba, 16, 4, 8)[0] > 150);
    }

    #[test]
    fn ico_header_and_entries_are_consistent() {
        let data = ico(&[16, 32]);
        assert_eq!(&data[..6], &[0, 0, 1, 0, 2, 0]);
        let entry = |i: usize| &data[6 + 16 * i..][..16];
        assert_eq!((entry(0)[0], entry(1)[0]), (16, 32));
        let size = u32::from_le_bytes([entry(0)[8], entry(0)[9], entry(0)[10], entry(0)[11]]);
        let offset = u32::from_le_bytes([entry(0)[12], entry(0)[13], entry(0)[14], entry(0)[15]]);
        assert_eq!(offset as usize, 6 + 32);
        assert_eq!(size as usize, 40 + 16 * 16 * 4 + 4 * 16);
        let next = u32::from_le_bytes([entry(1)[12], entry(1)[13], entry(1)[14], entry(1)[15]]);
        assert_eq!(next, offset + size);
        assert_eq!(data.len() as u32, next + 40 + 32 * 32 * 4 + 4 * 32);
    }
}
