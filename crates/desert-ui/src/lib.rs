//! Immediate-mode drawing and interaction in logical menu coordinates.
//! No platform, graphics API or settings dependencies.
mod atlas;
pub use atlas::{Atlas, Face, Icon};
pub use desert_render::{Color, Frame, Rect};
pub const WIDTH: f32 = 960.;
pub const HEIGHT: f32 = 660.;
pub const TEXT: Color = [236, 231, 217, 255];
pub const MUTED: Color = [165, 173, 166, 255];
pub const RULE: Color = [255, 247, 214, 32];
pub const HOVER: Color = [235, 211, 157, 22];

#[derive(Default, Clone, Debug)]
pub struct Input {
    pub pointer: [f32; 2],
    pub down: bool,
    pub pressed: bool,
    pub wheel: f32,
    pub escape: bool,
    pub enter: bool,
    pub backspace: bool,
    pub text: String,
    pub page: i32,
}

/// Position as a fraction of the space left around the panel. Keeping the
/// fraction across resizes also keeps an edge-aligned panel at that edge.
pub struct PanelPosition {
    fraction: [f32; 2],
    grab: Option<[f32; 2]>,
}

impl Default for PanelPosition {
    fn default() -> Self {
        Self { fraction: [0.5; 2], grab: None }
    }
}

impl PanelPosition {
    pub fn cancel_drag(&mut self) {
        self.grab = None;
    }

    pub fn moving(&self) -> bool {
        self.grab.is_some()
    }
}

pub struct Ui<'a> {
    atlas: &'a Atlas,
    frame: &'a mut Frame,
    origin: [f32; 2],
    scale: f32,
    pub clip: Rect,
    pub input: Input,
    pub accent: Color,
    pub blocked: bool,
}

impl<'a> Ui<'a> {
    pub fn begin(
        atlas: &'a Atlas,
        frame: &'a mut Frame,
        size: [f32; 2],
        scale: f32,
        mut input: Input,
        accent: Color,
    ) -> Self {
        frame.begin(size);
        let [w, h] = size;
        let scale = scale.min(w / (WIDTH + 24.)).min(h / (HEIGHT + 24.)).max(0.001);
        input.pointer = input.pointer.map(|px| px / scale);
        Self {
            atlas,
            frame,
            origin: [0.; 2],
            scale,
            input,
            clip: Rect(0., 0., w / scale, h / scale),
            accent,
            blocked: false,
        }
    }

    /// Call before drawing. The drag anchor is in panel coordinates, so
    /// neither grabbing off-centre nor changing DPI makes the panel jump.
    pub fn place_panel(&mut self, position: &mut PanelPosition, handle: Rect) {
        let [w, h] = self.frame.size;
        let [px, py] = self.input.pointer;
        let dx = (w - WIDTH * self.scale).max(0.);
        let dy = (h - HEIGHT * self.scale).max(0.);
        if self.blocked || self.input.pressed {
            position.cancel_drag();
        }
        if let Some([gx, gy]) = position.grab {
            if dx > 0. {
                position.fraction[0] = ((px - gx) * self.scale / dx).clamp(0., 1.);
            }
            if dy > 0. {
                position.fraction[1] = ((py - gy) * self.scale / dy).clamp(0., 1.);
            }
            if !self.input.down {
                position.cancel_drag();
            }
        }
        let [fx, fy] = position.fraction;
        self.origin = [(dx * fx).round(), (dy * fy).round()];
        let [left, top] = self.origin.map(|offset| offset / self.scale);
        self.input.pointer = [px - left, py - top];
        self.clip.0 = -left;
        self.clip.1 = -top;
        if self.input.down && self.clicked(handle) {
            position.grab = Some(self.input.pointer);
        }
        self.blocked |= position.moving();
    }

    fn physical(&self, r: Rect) -> Rect {
        let x = (r.0 * self.scale + self.origin[0]).round();
        let y = (r.1 * self.scale + self.origin[1]).round();
        Rect(
            x,
            y,
            ((r.0 + r.2) * self.scale + self.origin[0]).round() - x,
            ((r.1 + r.3) * self.scale + self.origin[1]).round() - y,
        )
    }
    pub fn image(&mut self, r: Rect, uv: Rect, c: Color) {
        self.frame.quad(self.physical(r), uv, c, self.physical(self.clip));
    }
    pub fn fill(&mut self, r: Rect, c: Color) {
        self.image(r, Rect(2. / 2048., 2. / 1024., 0., 0.), c);
    }
    pub fn outline(&mut self, Rect(x, y, w, h): Rect, c: Color) {
        for r in [
            Rect(x, y, w, 1.),
            Rect(x, y + h - 1., w, 1.),
            Rect(x, y, 1., h),
            Rect(x + w - 1., y, 1., h),
        ] {
            self.fill(r, c);
        }
    }
    pub fn icon(&mut self, icon: Icon, x: f32, y: f32, size: f32, c: Color) {
        self.image(Rect(x - size / 2., y - size / 2., size, size), icon.uv(), c);
    }
    pub fn scenery(&mut self, r: Rect) {
        self.image(r, self.atlas.scenery(), self.accent);
    }
    pub fn width(&self, face: Face, s: &str) -> f32 {
        s.chars().filter_map(|c| self.atlas.letter(face, c)).map(|l| l.advance).sum()
    }
    pub fn text(&mut self, face: Face, mut x: f32, cy: f32, s: &str, color: Color) {
        for c in s.chars() {
            if let Some(l) = self.atlas.letter(face, c) {
                let Rect(dx, dy, w, h) = l.bounds;
                if w > 0. {
                    self.image(Rect(x + dx, cy - face.height() / 2. + dy, w, h), l.uv, color);
                }
                x += l.advance;
            }
        }
    }
    pub fn center(&mut self, face: Face, r: Rect, s: &str, c: Color) {
        self.text(face, r.0 + (r.2 - self.width(face, s)) / 2., r.1 + r.3 / 2., s, c);
    }
    pub fn lines(&self, w: f32, s: &str) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        let mut width = 0.;
        let space = self.width(Face::Small, " ");
        for word in s.split_whitespace() {
            let next = self.width(Face::Small, word);
            if !line.is_empty() && width + next + space > w {
                lines.push(std::mem::take(&mut line));
                width = 0.;
            }
            if !line.is_empty() {
                line.push(' ');
                width += space;
            }
            line.push_str(word);
            width += next;
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
    pub fn wrapped(&mut self, x: f32, mut y: f32, w: f32, s: &str, color: Color) -> f32 {
        for line in self.lines(w, s) {
            self.text(Face::Small, x, y, &line, color);
            y += 19.;
        }
        y
    }
    pub fn hot(&self, r: Rect) -> bool {
        !self.blocked && self.clip.contains(self.input.pointer) && r.contains(self.input.pointer)
    }
    pub fn clicked(&self, r: Rect) -> bool {
        self.input.pressed && self.hot(r)
    }
    pub fn button(&mut self, r: Rect, label: &str, selected: bool) -> bool {
        let hot = self.hot(r);
        let mut tint = self.accent;
        tint[3] = if selected {
            40
        } else if hot {
            26
        } else {
            6
        };
        self.fill(r, tint);
        self.outline(r, if selected || hot { self.accent } else { RULE });
        self.center(Face::Body, r, label, if selected { self.accent } else { TEXT });
        self.clicked(r)
    }
    pub fn switch(&mut self, x: f32, y: f32, on: bool, progress: f32) {
        let track = if on { self.accent } else { [91, 101, 100, 255] };
        self.icon(Icon::Disc, x - 10., y, 22., track);
        self.icon(Icon::Disc, x + 10., y, 22., track);
        self.fill(Rect(x - 10., y - 10., 20., 20.), track);
        self.icon(
            Icon::Disc,
            x - 10. + progress * 20.,
            y,
            16.,
            if on { [31, 34, 31, 255] } else { TEXT },
        );
    }
    pub fn slider(&mut self, r: Rect, t: f32, dragging: bool) -> Option<f32> {
        let active = dragging.then(|| ((self.input.pointer[0] - r.0) / r.2).clamp(0., 1.));
        let t = active.unwrap_or(t);
        let y = r.1 + r.3 / 2.;
        self.fill(Rect(r.0, y - 1., r.2, 3.), [80, 85, 81, 255]);
        self.fill(Rect(r.0, y - 1., r.2 * t, 3.), self.accent);
        self.icon(
            Icon::Diamond,
            r.0 + r.2 * t,
            y,
            if self.hot(r) || dragging { 19. } else { 15. },
            self.accent,
        );
        active
    }
}
