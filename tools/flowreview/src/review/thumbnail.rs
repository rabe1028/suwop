use super::run::{PngHeader, decode_samples, sample_png};
use jpeg_encoder::{ColorType, Encoder};
use std::io;

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn sample(samples: &[u8], bytes: usize, index: usize, channel: usize, channels: usize) -> u8 {
    samples[(index * channels + channel) * bytes]
}

fn over_white(value: u8, alpha: u8) -> u8 {
    let value = u32::from(value);
    let alpha = u32::from(alpha);
    u8::try_from((value * alpha + 255 * (255 - alpha)) / 255).unwrap_or(u8::MAX)
}

fn rgb_over_white(header: &PngHeader, samples: &[u8]) -> io::Result<(Vec<u8>, usize, usize)> {
    let width = usize::try_from(header.width).map_err(|_| invalid("image too wide"))?;
    let height = usize::try_from(header.height).map_err(|_| invalid("image too tall"))?;
    let pixels = width
        .checked_mul(height)
        .filter(|&pixels| pixels > 0)
        .ok_or_else(|| invalid("empty image"))?;
    let bytes = if header.depth == 16 { 2 } else { 1 };
    let channels = samples.len() / pixels / bytes;
    if !(1..=4).contains(&channels) || samples.len() != pixels * channels * bytes {
        return Err(invalid("unsupported PNG samples"));
    }
    let mut rgb = Vec::with_capacity(pixels * 3);
    for index in 0..pixels {
        let channel = |channel| sample(samples, bytes, index, channel, channels);
        let (color, alpha) = match channels {
            1 => ([channel(0); 3], u8::MAX),
            2 => ([channel(0); 3], channel(1)),
            3 => ([channel(0), channel(1), channel(2)], u8::MAX),
            _ => ([channel(0), channel(1), channel(2)], channel(3)),
        };
        rgb.extend(color.map(|value| over_white(value, alpha)));
    }
    Ok((rgb, width, height))
}

fn overlaps(from: usize, to: usize) -> Vec<Vec<(usize, u64)>> {
    (0..to)
        .map(|out| {
            let (start, end) = (out * from, (out + 1) * from);
            (start / to..end.div_ceil(to))
                .map(|i| {
                    let covered = ((i + 1) * to).min(end) - (i * to).max(start);
                    (i, covered as u64)
                })
                .collect()
        })
        .collect()
}

fn shrink(rgb: &[u8], (width, height): (usize, usize), (to_w, to_h): (usize, usize)) -> Vec<u8> {
    let columns = overlaps(width, to_w);
    let total = (width * height) as u64;
    let mut out = Vec::with_capacity(to_w * to_h * 3);
    for rows in overlaps(height, to_h) {
        for columns in &columns {
            let mut sums = [0; 3];
            for &(y, tall) in &rows {
                for &(x, wide) in columns {
                    let pixel = (y * width + x) * 3;
                    for (sum, &value) in sums.iter_mut().zip(&rgb[pixel..pixel + 3]) {
                        *sum += u64::from(value) * tall * wide;
                    }
                }
            }
            out.extend(sums.map(|sum| u8::try_from((sum + total / 2) / total).unwrap_or(u8::MAX)));
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
pub struct Compression {
    pub percent: usize,
    pub quality: u8,
}

pub fn jpeg(png: &[u8], compression: Compression) -> io::Result<Vec<u8>> {
    let parsed = sample_png(png).map_err(|error| invalid(error.to_string()))?;
    let samples = decode_samples(&parsed).map_err(|error| invalid(error.to_string()))?;
    let (mut rgb, width, height) = rgb_over_white(&parsed.header, &samples)?;
    let scaled = |size: usize| (size * compression.percent).div_ceil(100).clamp(1, size);
    let (to_w, to_h) = (scaled(width), scaled(height));
    if (to_w, to_h) != (width, height) {
        rgb = shrink(&rgb, (width, height), (to_w, to_h));
    }
    let mut jpeg = Vec::new();
    let mut encoder = Encoder::new(&mut jpeg, compression.quality);
    encoder.set_progressive(true);
    encoder.set_optimized_huffman_tables(true);
    encoder
        .encode(
            &rgb,
            u16::try_from(to_w).map_err(|_| invalid("image too wide"))?,
            u16::try_from(to_h).map_err(|_| invalid("image too tall"))?,
            ColorType::Rgb,
        )
        .map_err(|error| invalid(error.to_string()))?;
    Ok(jpeg)
}
