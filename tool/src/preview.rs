//! Still preview of both screens, with the launcher's layout. There is no font
//! here, so texts are drawn as bars.

use crate::image::{self, Image};
use crate::package::Package;

const TAU: f32 = std::f32::consts::TAU;

fn asset(bytes: &[u8]) -> Image {
    image::decode(bytes, |_, _| Ok(())).expect("bundled asset")
}

struct Screen<'a> {
    out: &'a mut Image,
    x: i32,
    y: i32,
    w: i32,
}

impl Screen<'_> {
    fn blend(&mut self, x: i32, y: i32, [r, g, b, a]: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= 240 {
            return;
        }
        let i = ((self.y + y) as u32 * self.out.width) as usize + (self.x + x) as usize;
        let d = &mut self.out.px[i];
        let mix = |s: u8, d: u8| ((s as u32 * a as u32 + d as u32 * (255 - a as u32)) / 255) as u8;
        *d = [mix(r, d[0]), mix(g, d[1]), mix(b, d[2]), 255];
    }

    fn rect(&mut self, color: [u8; 4], x: i32, y: i32, w: i32, h: i32) {
        for j in y..y + h {
            for i in x..x + w {
                self.blend(i, j, color);
            }
        }
    }

    /// Texture multiplied by a color, like the GPU does.
    fn image(&mut self, img: &Image, tint: [u8; 4], x: i32, y: i32) {
        for (i, p) in img.px.iter().enumerate() {
            let (dx, dy) = (i as i32 % img.width as i32, i as i32 / img.width as i32);
            let c = std::array::from_fn(|k| (p[k] as u32 * tint[k] as u32 / 255) as u8);
            self.blend(x + dx, y + dy, c);
        }
    }
}

/// Full-size preview (400×480) and thumbnail for the launcher (100×120).
pub fn render(p: &Package) -> (Vec<u8>, Vec<u8>) {
    let t = &p.theme;
    let white = [255; 4];
    let bubble = asset(include_bytes!("../assets/bubble.png"));
    let mut out = Image::filled(400, 480, [0, 0, 0, 255]);

    let bubbles = |s: &mut Screen, seed: i32, n: i32, top: i32| {
        let [r, g, b, _] = t.color("bubble");
        for i in 0..n {
            let x = (i * 149 + seed) % 400 - 16;
            let y = top + (i * 83 + seed) % (240 - top);
            s.image(&bubble, [r, g, b, (90 + i * 37 % 120) as u8], x, y);
        }
    };

    let mut s = Screen {
        out: &mut out,
        x: 0,
        y: 0,
        w: 400,
    };
    match &p.images[0] {
        Some(bg) => s.image(bg, white, 0, 0),
        None => s.rect(t.color("top_background"), 0, 0, 400, 240),
    }
    if t.effect("wave") {
        let (crest, body) = (t.color("wave_highlight"), t.color("wave_color"));
        for x in 0..400 {
            let k = x as f32 / 400.0 * TAU;
            let y = 120 + (11.0 * (k * 1.3 + 1.0).sin() + 5.0 * (k * 2.7).sin()) as i32;
            for dy in 0..240 - y {
                let m = |i: usize| {
                    let (c, b) = (crest[i] as i32, body[i] as i32);
                    (c + (b - c) * dy.min(8) / 8) as u8
                };
                s.blend(x, y + dy, [m(0), m(1), m(2), m(3)]);
            }
        }
    }
    if t.effect("bubbles") {
        bubbles(&mut s, 40, 9, 150);
    }
    let default_logo = asset(include_bytes!("../assets/logo.png"));
    let center = 63 + default_logo.height as i32 / 2;
    let hud = t.color("hud_text");
    if t.show_logo != Some(false) {
        match &p.images[2] {
            Some(l) => {
                let (w, h) = (l.width as i32, l.height as i32);
                s.image(l, white, (400 - w) / 2, center - h / 2);
            }
            None if !t.title.is_empty() => {
                let w = (t.title.chars().count() as i32 * 14).min(340);
                s.rect(hud, 200 - w / 2, center - 8, w, 16);
            }
            None => {
                let x = (400 - default_logo.width as i32) / 2;
                s.image(&default_logo, white, x, 63);
            }
        }
    }
    if t.effect("clock") {
        s.rect(hud, 176, 6, 48, 7);
    }
    s.rect(t.color("bar"), 0, 216, 400, 24);
    s.rect(t.color("text"), 165, 225, 70, 6);

    let mut s = Screen {
        out: &mut out,
        x: 40,
        y: 240,
        w: 320,
    };
    match &p.images[1] {
        Some(bg) => s.image(bg, white, 0, 0),
        None => s.rect(t.color("bottom_background"), 0, 0, 320, 240),
    }
    if t.effect("bubbles") {
        bubbles(&mut s, 7, 8, 0);
    }
    let entry = asset(include_bytes!("../assets/appbubble.png"));
    let icon = asset(include_bytes!("../assets/defaultIcon.png"));
    let mut y = 4;
    for i in 0..4 {
        // The first one is selected and starred.
        let (x, color) = if i == 0 {
            s.image(&entry, t.color("selection"), 5, y + 4);
            (5, t.color("entry_starred"))
        } else {
            (9, t.color("entry"))
        };
        s.image(&entry, color, x, y);
        s.image(&icon, white, x + 8, y + 8);
        s.rect(t.color("text"), x + 66, y + 13, 90 + i * 17 % 40, 7);
        s.rect(t.color("text"), x + 70, y + 29, 130 - i * 23 % 50, 5);
        y += entry.height as i32 + if i == 0 { 8 } else { 4 };
    }
    (
        image::encode(&out),
        image::encode(&image::fit(out, 100, 120)),
    )
}
