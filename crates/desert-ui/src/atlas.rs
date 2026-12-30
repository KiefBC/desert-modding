//! Rasterise once on startup. Atlas coordinates survive a device reset.
use crate::{Color, Rect};
use ab_glyph::{Font, FontRef, ScaleFont, VariableFont};
use std::collections::HashMap;

const W: usize = 2048;
const H: usize = 1024;
const AA: f32 = 2.;
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Display,
    Body,
    Small,
}
impl Face {
    pub fn height(self) -> f32 {
        match self {
            Self::Display => 42.,
            Self::Body => 21.,
            Self::Small => 16.,
        }
    }
}
pub struct Letter {
    pub advance: f32,
    pub bounds: Rect,
    pub uv: Rect,
}
pub struct Atlas {
    pixels: Vec<u8>,
    letters: HashMap<(Face, char), Letter>,
}
fn coords(x: usize, y: usize, w: usize, h: usize) -> Rect {
    Rect(x as f32 / W as f32, y as f32 / H as f32, w as f32 / W as f32, h as f32 / H as f32)
}
#[derive(Clone, Copy)]
pub enum Icon {
    Leaf,
    Compass,
    Settings,
    Debug,
    Diamond,
    Disc,
    Arrow,
    Close,
    Cursor,
    Crest,
    People,
    Bag,
}
impl Icon {
    fn origin(self) -> (usize, usize) {
        let i = self as usize;
        (8 + (i % 10) * 68, 4 + (i / 10) * 68)
    }
    pub fn uv(self) -> Rect {
        let (x, y) = self.origin();
        coords(x, y, 64, 64)
    }
    // Signed distance to strokes in a 32-unit square.
    fn coverage(self, x: f32, y: f32) -> f32 {
        let line = |a: f32, b: f32, c: f32, d: f32| {
            let (u, v) = (c - a, d - b);
            let t = (((x - a) * u + (y - b) * v) / (u * u + v * v)).clamp(0., 1.);
            (x - a - t * u).hypot(y - b - t * v)
        };
        let (u, v) = (x - 16., y - 16.);
        let r = u.hypot(v);
        let ring = |radius: f32| (r - radius).abs();
        let path = |lines: &[(f32, f32, f32, f32)]| {
            lines.iter().map(|&(a, b, c, d)| line(a, b, c, d)).fold(99., f32::min)
        };
        let dist = match self {
            Self::Disc => r - 14.,
            Self::Diamond => u.abs() + v.abs() - 14.,
            Self::Close => line(7., 7., 25., 25.).min(line(7., 25., 25., 7.)),
            Self::Arrow => line(11., 6., 21., 16.).min(line(21., 16., 11., 26.)),
            Self::Leaf => path(&[
                (5., 27., 25., 7.),
                (25., 7., 17., 8.),
                (17., 8., 9., 15.),
                (9., 15., 9., 23.),
                (9., 23., 17., 23.),
                (17., 23., 24., 16.),
                (24., 16., 25., 7.),
                (14., 18., 14., 11.),
                (17., 15., 24., 15.),
            ]),
            Self::Bag => path(&[
                (5., 10., 27., 10.),
                (5., 10., 4., 27.),
                (4., 27., 28., 27.),
                (28., 27., 27., 10.),
                (11., 12., 11., 6.),
                (11., 6., 16., 4.),
                (16., 4., 21., 6.),
                (21., 6., 21., 12.),
                (11., 19., 21., 19.),
            ]),
            Self::Compass => ring(11.).min(path(&[
                (11., 21., 14., 14.),
                (14., 14., 21., 11.),
                (21., 11., 18., 18.),
                (18., 18., 11., 21.),
            ])),
            Self::People => {
                let head = |cx: f32, cy: f32, radius: f32| ((x - cx).hypot(y - cy) - radius).abs();
                head(12., 10., 5.).min(head(23., 12., 3.5)).min(path(&[
                    (3., 26., 5., 21.), (5., 21., 9., 19.), (9., 19., 15., 19.),
                    (15., 19., 19., 21.), (19., 21., 21., 26.), (3., 26., 21., 26.),
                    (22., 19., 26., 20.), (26., 20., 29., 25.), (29., 25., 25., 25.),
                ]))
            }
            Self::Settings => path(&[
                (5., 9., 27., 9.),
                (5., 16., 27., 16.),
                (5., 23., 27., 23.),
                (11., 6., 11., 12.),
                (21., 13., 21., 19.),
                (14., 20., 14., 26.),
            ]),
            Self::Debug => path(&[
                (3., 16., 9., 16.),
                (9., 16., 12., 7.),
                (12., 7., 18., 25.),
                (18., 25., 22., 12.),
                (22., 12., 25., 16.),
                (25., 16., 29., 16.),
            ]),
            Self::Cursor => {
                if y >= 2.
                    && x >= 2.
                    && x < y * 0.87 + 2.
                    && (x * 1.25 + y < 31. || (x > y * 0.45 - 1. && x < y * 0.45 + 3. && y < 29.))
                {
                    0.
                } else {
                    99.
                }
            }
            Self::Crest => {
                let rays = (v.atan2(u) * 8.).sin().abs() * r;
                let sun = if v < 0. {
                    ring(8.).min(if r > 10. && r < 14. { rays / 8. } else { 99. })
                } else {
                    99.
                };
                sun.min(path(&[
                    (2., 17., 30., 17.),
                    (6., 21., 26., 21.),
                    (11., 25., 21., 25.),
                    (10., 17., 16., 10.),
                    (16., 10., 22., 17.),
                ])) + 0.28
            }
        };
        (2. * (1. - dist)).clamp(0., 1.)
    }
}
impl Atlas {
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    pub fn size(&self) -> [u32; 2] {
        [W as u32, H as u32]
    }
    pub fn scenery(&self) -> Rect {
        coords(720, 2, 480, 448)
    }
    pub fn letter(&self, face: Face, c: char) -> Option<&Letter> {
        self.letters.get(&(face, c)).or_else(|| self.letters.get(&(face, '?')))
    }
    fn put(&mut self, x: usize, y: usize, color: Color) {
        let start = (y * W + x) * 4;
        if let Some(p) = self.pixels.get_mut(start..start + 4) {
            p.copy_from_slice(&color);
        }
    }
    pub fn new() -> Result<Self, &'static str> {
        let mut atlas = Self { pixels: vec![0; W * H * 4], letters: HashMap::new() };
        // White RGB even in the gutters prevents dark fringes when the
        // straight-alpha texture is sampled linearly.
        for pixel in atlas.pixels.as_chunks_mut::<4>().0 {
            *pixel = [255, 255, 255, 0];
        }
        for y in 0..4 {
            for x in 0..4 {
                atlas.put(x, y, [255; 4]);
            }
        }
        for icon in [
            Icon::Leaf,
            Icon::Compass,
            Icon::Settings,
            Icon::Debug,
            Icon::Diamond,
            Icon::Disc,
            Icon::Arrow,
            Icon::Close,
            Icon::Cursor,
            Icon::Crest,
            Icon::People,
            Icon::Bag,
        ] {
            let (ox, oy) = icon.origin();
            for y in 0..64 {
                for x in 0..64 {
                    let a = icon.coverage((x as f32 + 0.5) / 2., (y as f32 + 0.5) / 2.);
                    atlas.put(ox + x, oy + y, [255, 255, 255, (255. * a) as u8]);
                }
            }
        }
        atlas.landscape();
        let (mut x, mut y, mut row) = (2, 454, 0);
        for face in [Face::Display, Face::Body, Face::Small] {
            let mut font = FontRef::try_from_slice(if face == Face::Display {
                include_bytes!("../fonts/CormorantGaramond.ttf")
            } else {
                include_bytes!("../fonts/Karla.ttf")
            })
            .map_err(|_| "invalid embedded font")?;
            font.set_variation(b"wght", if face == Face::Body { 480. } else { 600. });
            let scaled = font.as_scaled(face.height() * AA);
            for c in (' '..='~').chain("…·×–—’“”°−↑↓".chars()) {
                let id = font.glyph_id(c);
                let mut letter = Letter {
                    advance: scaled.h_advance(id) / AA,
                    bounds: Rect::default(),
                    uv: Rect::default(),
                };
                if let Some(outline) = scaled.outline_glyph(scaled.scaled_glyph(c)) {
                    let b = outline.px_bounds();
                    let (w, h) = (b.width() as usize, b.height() as usize);
                    if x + w + 2 > W {
                        x = 2;
                        y += row + 3;
                        row = 0;
                    }
                    if y + h + 2 > H {
                        return Err("font atlas full");
                    }
                    outline.draw(|dx, dy, a| {
                        atlas.put(
                            x + dx as usize,
                            y + dy as usize,
                            [255, 255, 255, (a * 255.) as u8],
                        )
                    });
                    letter.bounds = Rect(
                        b.min.x / AA,
                        (b.min.y + scaled.ascent()) / AA,
                        w as f32 / AA,
                        h as f32 / AA,
                    );
                    letter.uv = coords(x, y, w, h);
                    x += w + 3;
                    row = row.max(h);
                }
                atlas.letters.insert((face, c), letter);
            }
        }
        Ok(atlas)
    }

    // Distant ridges, engraved sun and stars in the navigation rail.
    fn landscape(&mut self) {
        let mut seed = 329u32;
        for x in 0..480 {
            let u = x as f32;
            let ridge = |layer: f32| {
                let a = u + layer * 193.;
                213. + layer * 51.
                    + (a * 0.019).sin() * 39.
                    + (a * 0.048).cos() * 13.
                    + (a * 0.137).sin() * 4.
                    + (a * 1.72).sin() * 2.
            };
            let heights = [ridge(0.), ridge(1.), ridge(2.), ridge(3.)];
            for y in 0..448 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let v = y as f32;
                let r = (u - 250.).hypot(v - 181.);
                let mut ink = if r < 55. {
                    192.
                } else if (r - 72.).abs() < 1. || (r - 104.).abs() < 0.8 || seed < 14_000_000 {
                    108.
                } else {
                    (170. - r).max(0.) * 0.28
                };
                for (i, h) in heights.iter().enumerate() {
                    if v > *h {
                        ink = 64. - i as f32 * 15. + (v - h) * 0.14;
                    }
                }
                let a = (ink + (seed >> 28) as f32 - 7.).clamp(0., 255.)
                    * (v / 90.).min(1.)
                    * ((448. - v) / 90.).min(1.);
                self.put(x + 720, y + 2, [255, 255, 255, a as u8]);
            }
        }
    }
}
