//! Text and icons.
use super::*;

impl Painter {
    /// Draw a shaped line with its pen at (x, baseline).
    pub fn shaped(&mut self, line: &Line, x: f32, baseline: f32, c: Color) {
        if !self.enabled || c.a <= 0.0 || self.alpha <= 0.0 || line.glyphs.is_empty() {
            return;
        }
        let s = self.scale;
        let (ox, oy) = ((x * s).round(), (baseline * s).round());
        let top = self.stack.last().unwrap();
        let clip = top.px;
        let id = top.id;
        // Coarse reject with generous vertical extents.
        let ext = 40.0 * s + line.width;
        if oy - ext > clip[3] || oy + ext < clip[1] || ox > clip[2] || ox + (line.width + 8.0) * s < clip[0] {
            return;
        }
        while self.color_faces.len() < self.text.faces.len() {
            let f = self.text.faces[self.color_faces.len()].is_color();
            self.color_faces.push(f);
        }
        if let Some(a) = &mut self.audit {
            let h = line.size;
            a.push(TextRun {
                text: line.text.clone(),
                rect: rect(ox / s, oy / s - h * 0.74, line.width, h * 0.76),
                clip: self.stack.last().unwrap().rect,
                scroll: self.stack.last().unwrap().scroll,
                color: c.fade(self.alpha),
                layer: self.cur,
                at: self.layers[self.cur].insts.len(),
                size: h,
                icon: false,
            });
        }
        let lum = ct::lum_bucket(c.lum());
        let half = self.col(c);
        let white = self.col(Color::WHITE.alpha(c.a));
        for g in &line.glyphs {
            let color = self.color_faces[g.face as usize];
            let q = (g.x * s * 4.0 + 0.5).floor() as i32;
            let (ix, sub) = (q >> 2, (q & 3) as u64);
            let gx = ox + ix as f32;
            if gx > clip[2] + 4.0 {
                break;
            }
            let key = if color {
                (g.face as u64) << 32 | (g.gid as u64) << 16 | 1 << 8
            } else {
                (g.face as u64) << 32 | (g.gid as u64) << 16 | sub << 4 | lum as u64
            };
            let atlas = if color { &mut self.emoji } else { &mut self.mask };
            let slot = match atlas.get(key) {
                Some(s) => s,
                None => {
                    let face = &self.text.faces[g.face as usize];
                    match ct::raster(face, g.gid, s, if color { 0.0 } else { sub as f32 * 0.25 }, lum, self.p3) {
                        Some(b) => atlas.insert(key, b.w, b.h, b.left, b.top, &b.data),
                        None => {
                            atlas.insert_empty(key);
                            None
                        }
                    }
                }
            };
            let Some(sl) = slot else { continue };
            let x0 = gx + sl.left as f32;
            let y0 = oy + (g.y * s).round() + sl.top as f32;
            let r = [x0, y0, x0 + sl.w as f32, y0 + sl.h as f32];
            if r[0] >= clip[2] || r[1] >= clip[3] || r[2] <= clip[0] || r[3] <= clip[1] {
                continue;
            }
            self.glyphs += 1;
            let l = &mut self.layers[self.cur];
            l.mode(Mode::Any);
            l.insts.push(Inst {
                rect: r,
                a: [sl.x as f32, sl.y as f32, 0.0, 0.0],
                c0: if color { white } else { half },
                kind: if color { k::EMOJI } else { k::GLYPH },
                clip: id,
                ..Z
            });
        }
    }
    /// Draw a single line with its pen at (x, baseline). Returns its width.
    pub fn text(&mut self, x: f32, baseline: f32, s: &str, f: Font, c: Color) -> f32 {
        let l = self.text.line(s, f);
        self.shaped(&l, x, baseline, c);
        l.width
    }
    /// Baseline of a line box centered on `cy`, snapped to device pixels.
    pub fn baseline(&self, cy: f32, f: Font) -> f32 {
        self.snap(cy + (f.bl - f.lh * 0.5) * self.text.letters())
    }
    fn hear(&mut self, s: &str) {
        if let Some(w) = self.words.as_mut().filter(|_| !s.trim().is_empty()) {
            w.push(s.trim().into());
        }
    }
    /// Draw a single line vertically centered in a rect, elided when too wide. Returns the rect the text covers.
    pub fn text_in(&mut self, r: Rect, s: &str, f: Font, c: Color, al: Align) -> Rect {
        self.text_elided(r, s, f, c, al, Elide::End)
    }
    /// Unit behind a number whose baseline is `by`. Latin units stand on it; Han units of a smaller size are centred on the digits, which
    /// is half a point higher.
    pub fn unit(&mut self, x: f32, by: f32, s: &str, number: Font, f: Font, c: Color) -> f32 {
        let han = s.chars().any(|c| ('\u{2e80}'..='\u{9fff}').contains(&c));
        let lift = if han && number.size > f.size { (number.size - f.size).min(1.0) * 0.5 } else { 0.0 };
        self.text(x, by - (lift * self.scale).floor() / self.scale, s, f, c)
    }
    pub fn text_elided(&mut self, r: Rect, s: &str, f: Font, c: Color, al: Align, el: Elide) -> Rect {
        self.hear(s);
        let l = self.text.elide(s, f, r.w, el);
        let x = match al {
            Align::Left => r.x,
            Align::Center => r.x + (r.w - l.width) * 0.5,
            Align::Right => r.r() - l.width,
        };
        let b = self.baseline(r.cy(), f);
        self.shaped(&l, x, b, c);
        rect(x, b - f.bl, l.width, f.lh)
    }
    /// Draw wrapped text from the top of a rect. Returns its height.
    pub fn text_wrapped(&mut self, r: Rect, s: &str, f: Font, c: Color, al: Align, max_lines: usize) -> f32 {
        self.hear(s);
        let p = self.text.wrap_limited(s, f, r.w, max_lines);
        for (i, l) in p.lines.iter().enumerate() {
            let y = r.y + i as f32 * p.line_height;
            if y > self.clip_rect().b() {
                break;
            }
            let x = match al {
                Align::Left => r.x,
                Align::Center => r.x + (r.w - l.line.width) * 0.5,
                Align::Right => r.r() - l.line.width,
            };
            self.shaped(&l.line, x, y + f.bl, c);
        }
        p.height
    }
    /// Draw an icon of `size` points centered in a rect. Unknown names draw a hollow box.
    pub fn icon(&mut self, r: Rect, name: &str, size: f32, c: Color) {
        let s = self.scale;
        let px = (size * s).round().clamp(1.0, 512.0);
        let x = ((r.cx() * s) - px * 0.5).round();
        let y = ((r.cy() * s) - px * 0.5).round();
        self.icon_px(x, y, px as u32, name, c, false);
    }
    /// Icon drawn with half its stroke: large ones beside text (empty states, 2.18).
    pub fn icon_light(&mut self, r: Rect, name: &str, size: f32, c: Color) {
        let s = self.scale;
        let px = (size * s).round().clamp(1.0, 512.0);
        let x = ((r.cx() * s) - px * 0.5).round();
        let y = ((r.cy() * s) - px * 0.5).round();
        self.icon_px(x, y, px as u32, name, c, true);
    }
    /// The wordmark in a height, left aligned in the rect. Returns its width.
    pub fn wordmark(&mut self, r: Rect, height: f32, c: Color) -> f32 {
        use crate::render::icons::{WORDMARK, wordmark};
        let s = self.scale;
        let h = (height * s).round().clamp(8.0, 512.0);
        let w = (h * WORDMARK.0 / WORDMARK.1).round();
        if self.enabled {
            let key = 1 << 61 | h as u64;
            let slot: Option<Slot> = match self.mask.get(key) {
                Some(s) => s,
                None => {
                    let d = ct::raster_path(&wordmark(), [0.0, 0.0, WORDMARK.0, WORDMARK.1], w as u32, h as u32);
                    self.mask.insert(key, w as u32, h as u32, 0, 0, &d)
                }
            };
            if let Some(sl) = slot {
                let (x, y) = ((r.x * s).round(), (r.cy() * s - h * 0.5).round());
                let i = Inst { rect: [x, y, x + w, y + h], a: [sl.x as f32, sl.y as f32, 0.0, 0.0], c0: self.col(c), kind: k::GLYPH, ..Z };
                self.push(i);
            }
        }
        w / s
    }
    fn icon_px(&mut self, x: f32, y: f32, px: u32, name: &str, c: Color, light: bool) {
        if !self.enabled || c.a <= 0.0 {
            return;
        }
        let Some(idx) = self.icons.find(name) else {
            if !self.missing_icons.iter().any(|n| n == name) {
                self.missing_icons.push(name.into());
            }
            let s = self.scale;
            self.stroke(rect(x / s + 1.0, y / s + 1.0, px as f32 / s - 2.0, px as f32 / s - 2.0), 2.0, 1.0, c);
            return;
        };
        let key = 1 << 62 | (light as u64) << 60 | (idx as u64) << 16 | px as u64;
        let slot: Option<Slot> = match self.mask.get(key) {
            Some(s) => s,
            None => {
                let grid = [0.0, 0.0, crate::render::icons::GRID, crate::render::icons::GRID];
                let d = if light {
                    let thin: Vec<_> =
                        self.icons.layers(idx).iter().cloned().map(|l| ct::PathLayer { width: l.width * 0.5, ..l }).collect();
                    ct::raster_path(&thin, grid, px, px)
                } else {
                    ct::raster_path(self.icons.layers(idx), grid, px, px)
                };
                self.mask.insert(key, px, px, 0, 0, &d)
            }
        };
        let Some(sl) = slot else { return };
        if let Some(a) = self.audit.as_mut().filter(|_| self.audit_icons) {
            let (s, top) = (self.scale, self.stack.last().unwrap());
            a.push(TextRun {
                text: name.into(),
                rect: rect(x / s, y / s, px as f32 / s, px as f32 / s),
                clip: top.rect,
                scroll: top.scroll,
                color: c.fade(self.alpha),
                layer: self.cur,
                at: self.layers[self.cur].insts.len(),
                size: px as f32 / s,
                icon: true,
            });
        }
        let i = Inst {
            rect: [x, y, x + px as f32, y + px as f32],
            a: [sl.x as f32, sl.y as f32, 0.0, 0.0],
            c0: self.col(c),
            kind: k::GLYPH,
            ..Z
        };
        self.push(i);
    }
}
