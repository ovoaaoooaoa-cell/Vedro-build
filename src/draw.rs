use super::*;
use fontdue::Font;
use std::collections::HashMap;
use tiny_skia::*;

pub struct Canvas {
    pub pix: Pixmap,
    scale: f32,
    fonts: [Font; 3],
    glyphs: HashMap<(usize, u32, char), (fontdue::Metrics, Vec<u8>)>,
    logo: Pixmap,
}
impl Canvas {
    pub fn new(scale: f32) -> Self {
        let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts");
        let font = |names: &[&str]| {
            names
                .iter()
                .find_map(|s| {
                    Font::from_bytes(std::fs::read(dir.join(s)).ok()?, Default::default()).ok()
                })
                .unwrap()
        };
        let bytes: &[u8] = if scale <= 1.0 {
            include_bytes!(concat!(env!("OUT_DIR"), "/logo40.png"))
        } else {
            include_bytes!(concat!(env!("OUT_DIR"), "/logo80.png"))
        };
        Self {
            pix: Pixmap::new(
                (W as f32 * scale).round() as u32,
                (H as f32 * scale).round() as u32,
            )
            .unwrap(),
            scale,
            fonts: [
                Font::from_bytes(
                    include_bytes!("../assets/Onest450.ttf") as &[u8],
                    Default::default(),
                )
                .unwrap(),
                Font::from_bytes(
                    include_bytes!("../assets/Onest640.ttf") as &[u8],
                    Default::default(),
                )
                .unwrap(),
                font(&["CascadiaMono.ttf", "consola.ttf"]),
            ],
            glyphs: HashMap::new(),
            logo: Pixmap::decode_png(bytes).unwrap(),
        }
    }
    fn transform(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }
    fn ink(v: u8) -> Paint<'static> {
        let mut p = Paint::default();
        p.set_color_rgba8(v, v, v, 255);
        p
    }
    fn box_fill(&mut self, [x, y, w, h]: Area, r: i32, v: u8) {
        let (x, y, w, h, r) = (x as f32, y as f32, w as f32, h as f32, r as f32);
        let mut b = PathBuilder::new();
        let d = r * 0.447715;
        b.move_to(x + r, y);
        b.line_to(x + w - r, y);
        b.cubic_to(x + w - d, y, x + w, y + d, x + w, y + r);
        b.line_to(x + w, y + h - r);
        b.cubic_to(x + w, y + h - d, x + w - d, y + h, x + w - r, y + h);
        b.line_to(x + r, y + h);
        b.cubic_to(x + d, y + h, x, y + h - d, x, y + h - r);
        b.line_to(x, y + r);
        b.cubic_to(x, y + d, x + d, y, x + r, y);
        b.close();
        self.pix.fill_path(
            &b.finish().unwrap(),
            &Self::ink(v),
            FillRule::Winding,
            self.transform(),
            None,
        )
    }
    fn line(&mut self, pts: &[(i32, i32)], v: u8) {
        let mut b = PathBuilder::new();
        b.move_to(pts[0].0 as f32, pts[0].1 as f32);
        for &(x, y) in &pts[1..] {
            b.line_to(x as f32, y as f32)
        }
        let pen = Stroke {
            width: 1.55,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.pix.stroke_path(
            &b.finish().unwrap(),
            &Self::ink(v),
            &pen,
            self.transform(),
            None,
        )
    }
    fn text(&mut self, [x, y, max]: [i32; 3], s: &str, face: usize, size: i32, v: u8) {
        let px = size as f32 * self.scale;
        let font = &self.fonts[face];
        let mut left = x as f32 * self.scale;
        let base = (y as f32 * self.scale).round() as i32;
        let stride = self.pix.width() as usize;
        let data = self.pix.data_mut();
        let mut chars = s.chars().peekable();
        while let Some(mut ch) = chars.next() {
            let cut = chars.peek().is_some() && left + px * 1.35 > ((x + max) as f32 * self.scale);
            if cut {
                ch = '…'
            }
            let (m, alpha) = self
                .glyphs
                .entry((face, px.to_bits(), ch))
                .or_insert_with(|| font.rasterize(ch, px));
            let top = base - m.ymin - m.height as i32;
            for row in 0..m.height {
                let offset = ((top + row as i32) as usize * stride
                    + (left.round() as i32 + m.xmin) as usize)
                    * 4;
                for col in 0..m.width {
                    let i = offset + col * 4;
                    let a = alpha[row * m.width + col] as u32;
                    let c = ((data[i] as u32 * (255 - a) + a * v as u32 + 127) / 255) as u8;
                    data[i..i + 3].fill(c);
                }
            }
            left += m.advance_width;
            if cut {
                break;
            }
        }
    }
    fn button(&mut self, a: &App, id: usize, r: i32, base: u8, hot: u8) -> Area {
        let p = a.press[id];
        let t = a.hover[id];
        let inset = (p * 2.).round() as i32;
        let [x, y, w, h] = area(id);
        let rect = [x + inset, y + inset, w - 2 * inset, h - 2 * inset];
        if a.focus == id {
            self.box_fill([x - 3, y - 3, w + 6, h + 6], r + 3, 210);
            self.box_fill([x - 2, y - 2, w + 4, h + 4], r + 2, 15)
        }
        let tone = base as f32 + (hot as f32 - base as f32) * t;
        self.box_fill(
            rect,
            r,
            (tone + (if base > 150 { -30. } else { 15. }) * p) as u8,
        );
        rect
    }
    // A compact radial pull with a slight twist. Only the cursor's neighbourhood moves.
    fn field(&mut self, a: &App) {
        let [cx, cy] = a.field;
        let stride = self.pix.width() as usize;
        let pixels = self.pix.data_mut();
        let gray = 59. + a.hover[1] * 6.;
        for row in 0..12 {
            for col in 0..49 {
                let x = 52. + col as f32 * 14.;
                let y = 89. + row as f32 * 14.;
                let (dx, dy) = (cx - x, cy - y);
                let d = (dx * dx + dy * dy).sqrt();
                let pull = (1. - d / 138.).max(0.).powi(2) * a.hover[1];
                let u = x + (dx * 0.74 - dy * 0.35) * pull;
                let v = y + (dy * 0.74 + dx * 0.35) * pull;
                let fade = ((u - 210.) / 385.).clamp(0., 1.);
                let radius = 0.46 + fade * 0.65 + pull * 0.35;
                if u > 44. && u < 732. && v > 80. && v < 252. {
                    // Only touch the few pixels covered by each antialiased dot.
                    let (u, v, r) = (u * self.scale, v * self.scale, radius * self.scale);
                    for py in (v - r).floor() as usize..=(v + r).ceil() as usize {
                        for px in (u - r).floor() as usize..=(u + r).ceil() as usize {
                            let x = px as f32 + 0.5 - u;
                            let y = py as f32 + 0.5 - v;
                            let coverage = (r + 0.5 - (x * x + y * y).sqrt()).clamp(0., 1.);
                            let i = (py * stride + px) * 4;
                            let base = pixels[i] as f32;
                            pixels[i..i + 3].fill((base + coverage * (gray - base)).round() as u8);
                        }
                    }
                }
            }
        }
    }
    pub fn render(&mut self, a: &App) {
        self.pix.fill(Color::TRANSPARENT);
        self.box_fill([0, 0, W, H], 23, 73);
        self.box_fill([1, 1, W - 2, H - 2], 22, 15);
        let k = 40. / self.logo.width() as f32;
        self.pix.draw_pixmap(
            0,
            0,
            self.logo.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bicubic,
                ..Default::default()
            },
            Transform::from_row(k, 0., 0., k, 31., 16.).post_scale(self.scale, self.scale),
            None,
        );
        self.text([83, 45, 210], "vedro build", 1, 28, 246);
        self.text([252, 44, 140], "by xxxspin", 0, 15, 164);
        self.button(a, 5, 10, 15, 45);
        self.button(a, 6, 10, 15, 60);
        self.line(&[(680, 34), (694, 34)], 210);
        self.line(&[(730, 28), (742, 40)], 220);
        self.line(&[(730, 40), (742, 28)], 220);
        let [x, y, w, h] = self.button(a, 1, 18, 55, 126);
        self.box_fill(
            [x + 1, y + 1, w - 2, h - 2],
            17,
            23 + (a.hover[1] * 9.) as u8,
        );
        self.field(a);
        let y = 112 + (a.press[1] * 3. - a.hover[1] * 2.).round() as i32;
        self.line(
            &[
                (66, y + 17),
                (66, y - 3),
                (68, y - 5),
                (77, y - 5),
                (81, y),
                (94, y),
                (96, y + 2),
                (96, y + 17),
                (94, y + 19),
                (68, y + 19),
                (66, y + 17),
            ],
            191,
        );
        self.line(&[(67, y + 5), (95, y + 5)], 191);
        let title = a
            .project
            .as_ref()
            .and_then(|p| {
                let path = p.path();
                let name = path.file_name()?;
                if matches!(
                    name.to_str(),
                    Some("main.py" | "app.py" | "__main__.py" | "main.rs")
                ) {
                    path.parent()?.file_name().or(Some(name))
                } else {
                    Some(name)
                }
            })
            .and_then(|n| n.to_str())
            .unwrap_or("Перетащи проект сюда");
        let size = if title.chars().count() > 33 { 24 } else { 30 };
        self.text([116, 130, 598], title, 1, size, 248);
        let path = a
            .project
            .as_ref()
            .map(|p| p.path().display().to_string())
            .unwrap_or("Папка проекта, Cargo.toml, файл .rs или .py".into());
        self.text([117, 161, 590], &path, 0, 16, 182);
        self.text(
            [117, 216, 225],
            if a.project.is_some() {
                "Сменить проект"
            } else {
                "Выбрать папку"
            },
            1,
            16,
            238,
        );
        let ax = if a.project.is_some() { 271 } else { 258 } + (a.hover[1] * 5.) as i32;
        self.line(&[(ax, 215), (ax + 10, 205), (ax, 205)], 235);
        self.line(&[(ax + 10, 205), (ax + 10, 215)], 235);
        self.text([32, 293, 150], "Язык", 0, 15, 174);
        self.text(
            [32, 332, 160],
            a.project.as_ref().map(Project::label).unwrap_or("Авто"),
            1,
            18,
            241,
        );
        self.text([206, 293, 320], "Способ сборки", 0, 15, 174);
        if a.project.is_some() {
            let [x, y, _, _] = self.button(a, 16, 8, 27, 48);
            let n =
                a.options.iter().filter(|v| **v).count() + usize::from(!a.flags[a.mode].is_empty());
            let title = if n == 0 {
                "Параметры".to_owned()
            } else {
                format!("Параметры · {n}")
            };
            self.text(
                [x + 13, y + 20, 118],
                &title,
                0,
                15,
                if a.worker.is_some() { 145 } else { 228 },
            );
        }
        self.button(a, 4, 11, 33, 49);
        let mode = a
            .project
            .as_ref()
            .map(|p| p.modes()[a.mode].title())
            .unwrap_or("Выбери проект");
        self.text(
            [222, 332, 303],
            mode,
            0,
            16,
            if a.enabled(4) { 239 } else { 162 },
        );
        let progress = a.open * a.open * (3. - 2. * a.open);
        let dy = (3. - 6. * progress).round() as i32;
        self.line(&[(531, 326 - dy), (537, 326 + dy), (543, 326 - dy)], 203);
        self.button(a, 2, 11, if a.enabled(2) { 245 } else { 45 }, 211);
        self.text(
            [if a.worker.is_some() { 622 } else { 605 }, 332, 136],
            if a.worker.is_some() {
                "Сборка…"
            } else {
                "Собрать EXE"
            },
            1,
            17,
            if a.enabled(2) { 14 } else { 178 },
        );
        self.box_fill([32, 378, 712, 1], 0, 51);
        self.text([32, 415, 185], "Журнал сборки", 1, 19, 238);
        self.text(
            [219, 414, 240],
            if a.error {
                "Ошибка"
            } else if a.worker.is_some() {
                "В работе"
            } else if a.result.is_some() {
                "Готово"
            } else {
                ""
            },
            0,
            15,
            192,
        );
        self.button(a, 3, 9, 15, 41);
        self.button(a, 7, 9, 15, 41);
        self.text(
            [487, 414, 150],
            "Открыть папку",
            1,
            15,
            if a.enabled(3) { 242 } else { 151 },
        );
        self.text(
            [if a.copied > 0 { 633 } else { 644 }, 414, 120],
            if a.copied > 0 {
                "Скопировано"
            } else {
                "Копировать"
            },
            1,
            15,
            if a.enabled(7) { 242 } else { 151 },
        );
        self.box_fill([32, 437, 712, 151], 13, 8);
        if a.lines.is_empty() {
            self.text([51, 467, 650], "Здесь появится вывод сборщика", 2, 14, 148)
        }
        let end = a.lines.len().saturating_sub(a.scroll);
        for (i, s) in a.lines.range(end.saturating_sub(6)..end).enumerate() {
            self.text([51, 463 + i as i32 * 21, 666], s, 2, 14, 205);
        }
        if a.lines.len() > 6 {
            let len = a.lines.len();
            let h = (129 * 6 / len).max(22);
            let pos = 448 + (129 - h) * (end - 6) / (len - 6);
            self.button(a, 8, 4, 18, 42);
            self.box_fill(
                [731, pos as i32, 4, h as i32],
                2,
                108 + (a.hover[8] * 100.) as u8,
            );
        }
        if a.worker.is_some() {
            self.box_fill([32 + (a.tick - 300).abs() * 2, 377, 112, 3], 1, 240)
        }
        if progress > 0.
            && let Some(project) = &a.project
        {
            let count = if a.settings {
                project.options().len() + 1
            } else {
                project.modes().len()
            };
            let y = 356 - ((1. - progress) * 14.).round() as i32;
            // Blend just the menu rectangle back into the live background.
            let background = if progress < 1. {
                let region = Rect::from_xywh(204., y as f32 - 2., 358., (16 + count * 41) as f32)
                    .unwrap()
                    .transform(self.transform())
                    .unwrap()
                    .round_out()
                    .unwrap();
                self.pix.clone_rect(region).map(|p| (region, p))
            } else {
                None
            };
            self.box_fill([206, y, 354, 12 + count as i32 * 41], 14, 83);
            self.box_fill([207, y + 1, 352, 10 + count as i32 * 41], 13, 29);
            for i in 0..count {
                let (title, checked) = if a.settings {
                    if i == project.options().len() {
                        ("Свои аргументы…", !a.flags[a.mode].is_empty())
                    } else {
                        (project.options()[i], a.options[i])
                    }
                } else {
                    (project.modes()[i].title(), i == a.mode)
                };
                let row = y + 6 + i as i32 * 41;
                let t = a.hover[i + 10];
                self.box_fill(
                    [212, row, 342, 41],
                    9,
                    if a.focus == i + 10 {
                        68
                    } else {
                        29 + (t * 22. + a.press[i + 10] * 14.) as u8
                    },
                );
                self.text([224, row + 26, 297], title, 0, 16, 238);
                if checked {
                    self.line(&[(527, row + 21), (531, row + 25), (539, row + 16)], 247)
                }
            }
            if let Some((region, bg)) = background {
                self.pix.draw_pixmap(
                    region.x(),
                    region.y(),
                    bg.as_ref(),
                    &PixmapPaint {
                        opacity: 1. - progress,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        if let Some(prompt) = &a.prompt {
            for rgba in self.pix.data_mut().as_chunks_mut::<4>().0 {
                let shade = rgba[0] / 2;
                rgba[..3].fill(shade);
            }
            let (title, details, confirm) = match prompt {
                Prompt::Flags => {
                    self.box_fill([59, 173, 658, 240], 18, 83);
                    self.box_fill([60, 174, 656, 238], 17, 25);
                    self.text([86, 214, 594], "Свои аргументы", 1, 22, 244);
                    self.text(
                        [86, 244, 598],
                        "Только флаги и значения, без команды и имени исходника",
                        0,
                        15,
                        204,
                    );
                    self.box_fill([84, 260, 608, 46], 9, if a.selected { 70 } else { 12 });
                    let before = &a.draft[..a.caret];
                    let start = before.char_indices().rev().nth(48).map_or(0, |(i, _)| i);
                    let shown = format!("{}│{}", &before[start..], &a.draft[a.caret..]);
                    self.text([96, 289, 586], &shown, 2, 15, 245);
                    self.text(
                        [86, 330, 595],
                        if a.hint.is_empty() {
                            "Ctrl+V  Вставить      Ctrl+A  Выделить всё      ← →  Курсор"
                        } else {
                            &a.hint
                        },
                        0,
                        14,
                        205,
                    );
                    self.button(a, 9, 10, 46, 74);
                    self.button(a, 15, 10, 246, 214);
                    self.text([286, 371, 101], "Отмена", 1, 16, 234);
                    self.text([413, 371, 102], "Сохранить", 1, 16, 15);
                    return;
                }
                Prompt::Close => (
                    "Закрыть окно?",
                    "Сборка может продолжиться в фоне.",
                    "Закрыть",
                ),
                Prompt::Install(packages) => {
                    ("Установить через pip?", packages.as_str(), "Установить")
                }
            };
            self.box_fill([175, 222, 426, 185], 18, 96);
            self.box_fill([176, 223, 424, 183], 17, 25);
            self.text([205, 269, 368], title, 1, 22, 244);
            self.text([205, 304, 367], details, 0, 16, 197);
            self.button(a, 9, 10, 46, 74);
            self.button(a, 15, 10, 246, 214);
            self.text([286, 371, 101], "Отмена", 1, 16, 234);
            self.text(
                [
                    if matches!(prompt, Prompt::Close) {
                        424
                    } else {
                        409
                    },
                    371,
                    125,
                ],
                confirm,
                1,
                16,
                15,
            );
        }
    }
}
