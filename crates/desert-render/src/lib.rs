//! One straight-alpha RGBA atlas, one batch. Clip in framebuffer coordinates so
//! the preview and DX12 see identical geometry, including partial glyphs.
pub type Color = [u8; 4];

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);

impl Rect {
    pub fn contains(self, [x, y]: [f32; 2]) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
    pub fn intersect(self, other: Self) -> Option<Self> {
        let x = self.0.max(other.0);
        let y = self.1.max(other.1);
        let w = (self.0 + self.2).min(other.0 + other.2) - x;
        let h = (self.1 + self.3).min(other.1 + other.3) - y;
        (w > 0. && h > 0.).then_some(Self(x, y, w, h))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub col: Color,
}

#[derive(Default)]
pub struct Frame {
    pub size: [f32; 2],
    vertices: Vec<Vertex>,
    indices: Vec<u16>,
}

impl Frame {
    pub fn begin(&mut self, size: [f32; 2]) {
        self.size = size;
        self.vertices.clear();
        self.indices.clear();
    }
    pub fn vertices(&self) -> &[Vertex] {
        &self.vertices
    }
    pub fn indices(&self) -> &[u16] {
        &self.indices
    }
    pub fn quad(&mut self, dest: Rect, uv: Rect, color: Color, clip: Rect) {
        let Some(Rect(x, y, w, h)) = dest.intersect(clip) else { return };
        let Ok(base) = u16::try_from(self.vertices.len()) else { return };
        // Four vertices per quad, so even the final base (65532) fits.
        let vertex = |px, py| Vertex {
            pos: [px, py],
            col: color,
            uv: [uv.0 + (px - dest.0) / dest.2 * uv.2, uv.1 + (py - dest.1) / dest.3 * uv.3],
        };
        self.vertices.extend([
            vertex(x, y),
            vertex(x + w, y),
            vertex(x + w, y + h),
            vertex(x, y + h),
        ]);
        self.indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_interpolates_uv_and_rejects_empty_rects() {
        let mut f = Frame::default();
        for x in [-5., 10.] {
            f.quad(Rect(x, 0., 10., 10.), Rect(0., 0., 1., 1.), [255; 4], Rect(0., 0., 10., 5.));
        }
        assert_eq!(f.vertices.len(), 4);
        assert_eq!(f.vertices[0].uv, [0.5, 0.]);
        assert_eq!(f.vertices[2].uv, [1., 0.5]);
        assert_eq!(f.indices, [0, 1, 2, 0, 2, 3]);
    }
    #[test]
    fn no_index_wrap_on_overflow() {
        let mut f = Frame::default();
        let r = Rect(0., 0., 1., 1.);
        for _ in 0..17000 {
            f.quad(r, r, [255; 4], r);
        }
        assert_eq!(f.vertices.len(), 65536);
        assert_eq!(f.indices.iter().max(), Some(&65535));
    }
}
