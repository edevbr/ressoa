//! Desenho do ícone do Ressoa (um diapasão de pontas retas: duas hastes que vibram juntas e viram uma só,
//! como os canais que viram um som) em RGBA, e a gravação dele num arquivo .ico. Só usa a biblioteca padrão:
//! o `build.rs` inclui este arquivo por `#[path]` para embutir o mesmo ícone no executável, e a janela e o
//! topo da interface usam `render` direto.

/// O desenho é definido numa grade de 48 unidades (a grade dos ícones do Windows) e amostrado em qualquer
/// tamanho. Medidas tiradas da marca escolhida em 2026-12-14 (`docs/marca/`).
const GRID: f32 = 48.0;
/// Raio dos cantos do quadrado: 16% do lado.
const CORNER: f32 = 7.75;
const SAMPLES: u32 = 5;
/// Grafite #1F2226 (fundo do app) e giz #ECE8E0 (texto do app).
const TILE: [f32; 3] = [31.0, 34.0, 38.0];
const CHALK: [f32; 3] = [236.0, 232.0, 224.0];

/// Centro do diapasão, raio externo da curva, largura das hastes e da haste central, topo e base.
const CX: f32 = 24.0;
const BEND_Y: f32 = 24.0;
const OUTER: f32 = 8.0;
const TINE: f32 = 4.5;
const STEM: f32 = 3.75;
const TOP: f32 = 8.5;
const BOTTOM: f32 = 39.5;

/// Dentro do quadrado de cantos arredondados.
fn in_square(x: f32, y: f32) -> bool {
    let cx = x.clamp(CORNER, GRID - CORNER);
    let cy = y.clamp(CORNER, GRID - CORNER);
    (x - cx).powi(2) + (y - cy).powi(2) <= CORNER * CORNER
}

/// Dentro do diapasão. `bold` engrossa o traço igualmente para os dois lados (correção óptica dos tamanhos
/// pequenos, em que um traço de 1,5 px some).
fn in_fork(x: f32, y: f32, bold: f32) -> bool {
    let e = bold / 2.0;
    let dx = (x - CX).abs();
    let tines = y >= TOP - e && y <= BEND_Y && dx >= OUTER - TINE - e && dx <= OUTER + e;
    let r = (dx * dx + (y - BEND_Y).powi(2)).sqrt();
    let bend = y > BEND_Y && r >= OUTER - TINE - e && r <= OUTER + e;
    let stem = y >= BEND_Y + OUTER - TINE - e && y <= BOTTOM + e && dx <= STEM / 2.0 + e;
    tines || bend || stem
}

fn pixel(px: u32, py: u32, size: u32) -> [u8; 4] {
    let scale = GRID / size as f32;
    let bold = if size <= 24 { 0.6 } else { 0.0 };
    let (mut inside, mut chalk) = (0_u32, 0_u32);
    for sy in 0..SAMPLES {
        for sx in 0..SAMPLES {
            let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * scale;
            let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * scale;
            if in_square(x, y) {
                inside += 1;
                chalk += u32::from(in_fork(x, y, bold));
            }
        }
    }
    let samples = (SAMPLES * SAMPLES) as f32;
    let mix = if inside == 0 {
        0.0
    } else {
        chalk as f32 / inside as f32
    };
    let rgb = [0, 1, 2].map(|i| (TILE[i] + (CHALK[i] - TILE[i]) * mix).round() as u8);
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

/// Arquivo .ico com uma imagem (BMP de 32 bits com alfa) por tamanho; 256 vai como 0 no diretório, como
/// manda o formato.
// Usada só pelo `build.rs`, que inclui este módulo.
#[allow(dead_code)]
pub fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| dib(s)).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, image) in sizes.iter().zip(&images) {
        out.extend_from_slice(&[(size % 256) as u8, (size % 256) as u8, 0, 0]);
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
    fn render_has_transparent_corners_two_tines_and_a_stem() {
        let rgba = render(48);
        assert_eq!(rgba.len(), 48 * 48 * 4);
        assert_eq!(at(&rgba, 48, 0, 0)[3], 0, "canto transparente");
        let chalk = |x, y| at(&rgba, 48, x, y)[0] > 200;
        assert!(chalk(18, 15) && chalk(29, 15), "as duas hastes em giz");
        assert!(!chalk(24, 15), "vão entre as hastes no grafite");
        assert!(!chalk(24, 25), "fundo do U vazado, sem a haste subindo");
        assert!(chalk(24, 36), "haste central em giz");
        assert!(!chalk(24, 44), "base abaixo da haste no grafite");
    }

    #[test]
    fn small_sizes_keep_the_two_tines_apart() {
        let rgba = render(16);
        let row: Vec<bool> = (0..16).map(|x| at(&rgba, 16, x, 5)[0] > 140).collect();
        let tines = row.windows(2).filter(|w| !w[0] && w[1]).count();
        assert_eq!(tines, 2, "duas hastes separadas em 16 px: {row:?}");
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
