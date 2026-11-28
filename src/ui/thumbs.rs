//! Thumbnail loading. Each URL is fetched once on a small worker pool and
//! turned into three textures: the row thumbnail, and blurred colour/grey
//! versions for the row backdrop (the CSS `filter: blur() saturate()` layers).

use std::collections::HashMap;
use std::io::Read;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::{ColorImage, TextureHandle, TextureOptions};
use image::{RgbaImage, imageops::FilterType};

const WORKERS: usize = 6;
const MAX_BYTES: u64 = 15 * 1024 * 1024;

pub struct Thumb {
    pub thumb: TextureHandle,
    pub color: TextureHandle,
    pub grey: TextureHandle,
}

enum State {
    Loading,
    Failed,
    Ready(Thumb),
}

struct Decoded {
    thumb: ColorImage,
    color: ColorImage,
    grey: ColorImage,
}

pub struct ThumbCache {
    map: HashMap<String, State>,
    queue: Sender<String>,
    done: Receiver<(String, Option<Decoded>)>,
    fallback: Option<(TextureHandle, TextureHandle)>,
}

impl ThumbCache {
    pub fn new(ctx: &egui::Context) -> Self {
        let (queue, jobs) = channel::<String>();
        let (done_tx, done) = channel();
        let jobs = Arc::new(Mutex::new(jobs));
        for _ in 0..WORKERS {
            let jobs = jobs.clone();
            let done_tx = done_tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                loop {
                    let next = jobs.lock().ok().and_then(|rx| rx.recv().ok());
                    let Some(url) = next else { return };
                    let decoded = fetch(&url).and_then(|bytes| decode(&bytes));
                    if done_tx.send((url, decoded)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { map: HashMap::new(), queue, done, fallback: None }
    }

    /// Upload finished decodes. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((url, decoded)) = self.done.try_recv() {
            let state = match decoded {
                Some(d) => State::Ready(Thumb {
                    thumb: ctx.load_texture(format!("thumb:{url}"), d.thumb, TextureOptions::LINEAR),
                    color: ctx.load_texture(format!("color:{url}"), d.color, TextureOptions::LINEAR),
                    grey: ctx.load_texture(format!("grey:{url}"), d.grey, TextureOptions::LINEAR),
                }),
                None => State::Failed,
            };
            self.map.insert(url, state);
        }
    }

    /// The textures for `url`, starting a fetch the first time it's asked.
    pub fn get(&mut self, url: Option<&str>) -> Option<&Thumb> {
        let url = url.filter(|u| u.starts_with("http://") || u.starts_with("https://"))?;
        if !self.map.contains_key(url) {
            self.map.insert(url.to_string(), State::Loading);
            let _ = self.queue.send(url.to_string());
        }
        match self.map.get(url) {
            Some(State::Ready(t)) => Some(t),
            _ => None,
        }
    }

    /// The gradient used while a job has no thumbnail yet: (colour, grey).
    pub fn fallback(&mut self, ctx: &egui::Context) -> (&TextureHandle, &TextureHandle) {
        let (c, g) = self.fallback.get_or_insert_with(|| {
            (
                ctx.load_texture("fallback-color", fallback_color(), TextureOptions::LINEAR),
                ctx.load_texture("fallback-grey", fallback_grey(), TextureOptions::LINEAR),
            )
        });
        (c, g)
    }
}

fn fetch(url: &str) -> Option<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into();
    let mut resp = agent.get(url).header("User-Agent", "Airfetch").call().ok()?;
    let mut bytes = Vec::new();
    resp.body_mut().as_reader().take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn decode(bytes: &[u8]) -> Option<Decoded> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let thumb = image::imageops::resize(&cover(&img, 16, 9), 256, 144, FilterType::Triangle);
    // Small and blurred: scaled up across the card it reads as a soft glow.
    let w = 96u32;
    let h = ((img.height() as f32 / img.width().max(1) as f32) * w as f32).round().max(8.0) as u32;
    let small = image::imageops::resize(&img, w, h, FilterType::Triangle);
    let blurred = image::imageops::blur(&small, 3.0);
    let mut color = blurred.clone();
    let mut grey = blurred;
    for px in color.pixels_mut() {
        let [r, g, b] = saturate([px[0], px[1], px[2]], 1.55);
        *px = image::Rgba([r, g, b, 255]);
    }
    for px in grey.pixels_mut() {
        let [r, g, b] = saturate([px[0], px[1], px[2]], 0.0);
        let f = |c: u8| {
            let v = c as f32 / 255.0 * 0.62;
            (((v - 0.5) * 1.1 + 0.5).clamp(0.0, 1.0) * 255.0) as u8
        };
        *px = image::Rgba([f(r), f(g), f(b), 255]);
    }
    Some(Decoded { thumb: to_color_image(&thumb), color: to_color_image(&color), grey: to_color_image(&grey) })
}

/// Centre-crop to the given aspect (`object-fit: cover`).
fn cover(img: &RgbaImage, aw: u32, ah: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    let target = aw as f32 / ah as f32;
    let (cw, ch) = if w as f32 / h.max(1) as f32 > target {
        ((h as f32 * target).round() as u32, h)
    } else {
        (w, (w as f32 / target).round() as u32)
    };
    let (x, y) = ((w - cw.min(w)) / 2, (h - ch.min(h)) / 2);
    image::imageops::crop_imm(img, x, y, cw.min(w).max(1), ch.min(h).max(1)).to_image()
}

/// The CSS `saturate()` colour matrix.
fn saturate([r, g, b]: [u8; 3], s: f32) -> [u8; 3] {
    let (r, g, b) = (r as f32, g as f32, b as f32);
    let c = |v: f32| v.clamp(0.0, 255.0) as u8;
    [
        c((0.213 + 0.787 * s) * r + (0.715 - 0.715 * s) * g + (0.072 - 0.072 * s) * b),
        c((0.213 - 0.213 * s) * r + (0.715 + 0.285 * s) * g + (0.072 - 0.072 * s) * b),
        c((0.213 - 0.213 * s) * r + (0.715 - 0.715 * s) * g + (0.072 + 0.928 * s) * b),
    ]
}

fn to_color_image(img: &RgbaImage) -> ColorImage {
    ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
}

type Rgba = [f32; 4];

fn mix(base: [f32; 3], over: Rgba) -> [f32; 3] {
    let a = over[3];
    [base[0] * (1.0 - a) + over[0] * a, base[1] * (1.0 - a) + over[1] * a, base[2] * (1.0 - a) + over[2] * a]
}

/// `radial-gradient(rx% ry% at cx% cy%, color, transparent stop%)`.
fn radial(nx: f32, ny: f32, (cx, cy, rx, ry): (f32, f32, f32, f32), color: Rgba, stop: f32) -> Rgba {
    let d = (((nx - cx) / rx).powi(2) + ((ny - cy) / ry).powi(2)).sqrt();
    let a = color[3] * (1.0 - (d / stop)).clamp(0.0, 1.0);
    [color[0], color[1], color[2], a]
}

/// `linear-gradient(115deg, …)` sampled at normalized coordinates.
fn linear115(nx: f32, ny: f32, w: f32, h: f32, stops: &[(f32, [f32; 3])]) -> [f32; 3] {
    let th = 115f32.to_radians();
    let (dx, dy) = (th.sin(), -th.cos());
    let len = (w * dx).abs() + (h * dy).abs();
    let t = (((nx - 0.5) * w * dx + (ny - 0.5) * h * dy) / len + 0.5).clamp(0.0, 1.0);
    for pair in stops.windows(2) {
        let ((t0, c0), (t1, c1)) = (pair[0], pair[1]);
        if t <= t1 {
            let k = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
            return [c0[0] + (c1[0] - c0[0]) * k, c0[1] + (c1[1] - c0[1]) * k, c0[2] + (c1[2] - c0[2]) * k];
        }
    }
    stops.last().map(|s| s.1).unwrap_or([0.0; 3])
}

fn rgb(hex: u32) -> [f32; 3] {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0]
}

fn gradient_image(stops: &[(f32, [f32; 3])], top: Rgba, under: Rgba) -> ColorImage {
    let (w, h) = (192usize, 24usize);
    let mut px = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (nx, ny) = (x as f32 / (w - 1) as f32, y as f32 / (h - 1) as f32);
            // Card-shaped (≈ 8:1) so the ellipses stretch like the CSS ones.
            let base = linear115(nx, ny, 8.0, 1.0, stops);
            let c = mix(base, radial(nx, ny, (0.82, 0.70, 1.30, 1.50), under, 0.60));
            let c = mix(c, radial(nx, ny, (0.18, 0.30, 1.20, 1.40), top, 0.55));
            px.extend(c.iter().map(|v| (v * 255.0).round() as u8));
            px.push(255);
        }
    }
    ColorImage::from_rgba_unmultiplied([w, h], &px)
}

fn fallback_color() -> ColorImage {
    gradient_image(
        &[(0.0, rgb(0x162a55)), (0.55, rgb(0x2a1244)), (1.0, rgb(0x3a1650))],
        [10.0 / 255.0, 132.0 / 255.0, 1.0, 0.9],
        [138.0 / 255.0, 63.0 / 255.0, 252.0 / 255.0, 0.85],
    )
}

fn fallback_grey() -> ColorImage {
    gradient_image(
        &[(0.0, rgb(0x2a2a2d)), (0.55, rgb(0x1a1a1c)), (1.0, rgb(0x2d2d30))],
        [1.0, 1.0, 1.0, 0.32],
        [1.0, 1.0, 1.0, 0.18],
    )
}
