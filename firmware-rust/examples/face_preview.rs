//! Host-only preview of the exact RGB565 bands used by the LCD renderer.
use stackchan_super_core::face::{render_band, Eye, Emotion, Pose, HEIGHT, WIDTH, TILES, MAX_BAND_BYTES};
use std::{env, fs, io::{self, Write}, path::Path};

fn preview(path: &Path, pose: Pose) -> io::Result<()> {
    // A full buffer is convenient on a PC; firmware still uses only one band.
    let mut frame = vec![0u8; usize::from(WIDTH) * usize::from(HEIGHT)];
    let mut band = [0u8; MAX_BAND_BYTES];
    for tile in TILES {
        let mut row = 0;
        while row < tile.h {
            let rows = (tile.h - row).min(8);
            let len = render_band(pose, tile, row, rows, &mut band)
                .map_err(|e| io::Error::other(format!("render band: {e:?}")))?;
            for (i, pixel) in band[..len].chunks_exact(2).enumerate() {
                let x = usize::from(tile.x) + i % usize::from(tile.w);
                let y = usize::from(tile.y + row) + i / usize::from(tile.w);
                frame[y * usize::from(WIDTH) + x] = if pixel == [255, 255] { 255 } else { 0 };
            }
            row += rows;
        }
    }
    let mut file = fs::File::create(path)?;
    write!(file, "P5\n{WIDTH} {HEIGHT}\n255\n")?;
    file.write_all(&frame)?;
    println!("[INFO] PREVIEW={}", path.display());
    Ok(())
}

fn main() -> io::Result<()> {
    let out = env::args_os().nth(1).ok_or_else(|| io::Error::other(
        "usage: cargo run --example face_preview -- OUTPUT_DIR"))?;
    let out = Path::new(&out);
    fs::create_dir_all(out)?;
    let neutral = Pose::default();
    preview(&out.join("neutral.pgm"), neutral)?;
    let closed = Eye { open: 2, ..Eye::default() };
    preview(&out.join("blink.pgm"), Pose { left: closed, right: closed, ..neutral })?;
    preview(&out.join("speaking.pgm"), Pose { mouth_open: 100, ..neutral })?;
    preview(&out.join("happy.pgm"), Pose { emotion: Emotion::Happy, ..neutral })?;
    Ok(())
}
