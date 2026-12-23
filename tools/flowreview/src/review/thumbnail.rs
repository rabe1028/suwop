use super::run::{PngHeader, decode_samples, sample_png};
use jpeg_encoder::{ColorType, Encoder};
use std::io;

const QUALITY: u8 = 70;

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

fn half_size_rgb(header: &PngHeader, samples: &[u8]) -> io::Result<(Vec<u8>, u16, u16)> {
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
    let out_width = width.div_ceil(2);
    let out_height = height.div_ceil(2);
    let mut rgb = Vec::with_capacity(out_width * out_height * 3);
    for oy in 0..out_height {
        for ox in 0..out_width {
            let (mut red, mut green, mut blue, mut count) = (0u32, 0u32, 0u32, 0u32);
            for y in (oy * 2)..(oy * 2 + 2).min(height) {
                for x in (ox * 2)..(ox * 2 + 2).min(width) {
                    let index = y * width + x;
                    let (r, g, b, a) = match channels {
                        1 => {
                            let value = sample(samples, bytes, index, 0, channels);
                            (value, value, value, u8::MAX)
                        }
                        2 => {
                            let value = sample(samples, bytes, index, 0, channels);
                            (
                                value,
                                value,
                                value,
                                sample(samples, bytes, index, 1, channels),
                            )
                        }
                        3 => (
                            sample(samples, bytes, index, 0, channels),
                            sample(samples, bytes, index, 1, channels),
                            sample(samples, bytes, index, 2, channels),
                            u8::MAX,
                        ),
                        _ => (
                            sample(samples, bytes, index, 0, channels),
                            sample(samples, bytes, index, 1, channels),
                            sample(samples, bytes, index, 2, channels),
                            sample(samples, bytes, index, 3, channels),
                        ),
                    };
                    red += u32::from(over_white(r, a));
                    green += u32::from(over_white(g, a));
                    blue += u32::from(over_white(b, a));
                    count += 1;
                }
            }
            for value in [red, green, blue] {
                rgb.push(u8::try_from(value / count).unwrap_or(u8::MAX));
            }
        }
    }
    Ok((
        rgb,
        u16::try_from(out_width).map_err(|_| invalid("image too wide"))?,
        u16::try_from(out_height).map_err(|_| invalid("image too tall"))?,
    ))
}

pub fn half_size_jpeg(png: &[u8]) -> io::Result<Vec<u8>> {
    let parsed = sample_png(png).map_err(|error| invalid(error.to_string()))?;
    let samples = decode_samples(&parsed).map_err(|error| invalid(error.to_string()))?;
    let (rgb, width, height) = half_size_rgb(&parsed.header, &samples)?;
    let mut jpeg = Vec::new();
    Encoder::new(&mut jpeg, QUALITY)
        .encode(&rgb, width, height, ColorType::Rgb)
        .map_err(|error| invalid(error.to_string()))?;
    Ok(jpeg)
}
