//! Космос в разделе «ИИ»: глубокий чёрный фон, звёзды летят прямо на игрока из глубины,
//! в точке схода — далёкая чёрная дыра (аккреционный диск, фотонное кольцо, тень).
//! Статика (градиент, туманности, далёкие звёзды, дыра) считается один раз в [Space::base],
//! «летящие» звёзды дорисовываются каждый кадр — [Space::draw_flying].

use std::time::Instant;

/// Детерминированный генератор (фон перестраивается одинаково на любой размер окна).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 11) as f32 / (1u64 << 53) as f32
    }
    fn range(&mut self, n: i32) -> i32 {
        (self.next() % n.max(1) as u64) as i32
    }
}

#[derive(Clone, Copy)]
struct Star {
    x: f32,
    y: f32,
    z: f32,
    kind: u8,
    ph: f32,
    tw: f32,
}

/// Неподвижная далёкая звезда, которая просто мерцает (в фазе со своими соседями).
struct Twinkle {
    x: f32,
    y: f32,
    ph: f32,
    tw: f32,
    warm: bool,
}

pub struct Space {
    stars: Vec<Star>,
    twinkles: Vec<Twinkle>,
    t: f32,
    last: Instant,
    rng: Rng,
}

const STAR_N: usize = 210;

fn spawn(rng: &mut Rng, anywhere: bool) -> Star {
    // равномерно по диску радиусом ~1.2 (приближение Гаусса: сумма трёх равномерных)
    let dx = (rng.unit() + rng.unit() + rng.unit() - 1.5) * 0.86;
    let dy = (rng.unit() + rng.unit() + rng.unit() - 1.5) * 0.86;
    let z = if anywhere { rng.unit().powf(0.72) * 0.96 + 0.04 } else { 1.0 };
    let roll = rng.next() % 100;
    let kind = match roll {
        0..=13 => 1,  // голубоватые
        14..=26 => 2, // тёплые
        27..=32 => 3, // красные гиганты
        _ => 0,       // белые
    };
    let ph = rng.unit() * 6.2831853;
    let tw = 2.1 + rng.unit() * 2.4;
    Star { x: dx, y: dy, z, kind, ph, tw }
}

#[inline]
fn pack(r: f32, g: f32, b: f32) -> u32 {
    let c = |v: f32| v.clamp(0.0, 255.0) as u32;
    c(r) << 16 | c(g) << 8 | c(b)
}

#[inline]
fn add(dst: u32, src: u32, k: f32) -> u32 {
    let c = |v: u32| (v as f32 * k) as i32;
    let r = (((dst >> 16) & 0xFF) as i32 + c((src >> 16) & 0xFF)).clamp(0, 255) as u32;
    let g = (((dst >> 8) & 0xFF) as i32 + c((src >> 8) & 0xFF)).clamp(0, 255) as u32;
    let b = ((dst & 0xFF) as i32 + c(src & 0xFF)).clamp(0, 255) as u32;
    r << 16 | g << 8 | b
}

/// Мягкие туманности — три-четыре цветных пятна на весь кадр
fn nebula(u: f32, v: f32, r: &mut f32, g: &mut f32, b: &mut f32) {
    const SPOTS: [(f32, f32, (f32, f32, f32), f32, f32); 4] = [
        (0.18, 0.26, (58.0, 46.0, 112.0), 0.34, 0.36),
        (0.80, 0.64, (78.0, 34.0, 74.0), 0.30, 0.33),
        (0.68, 0.14, (16.0, 52.0, 76.0), 0.28, 0.30),
        (0.30, 0.80, (40.0, 54.0, 30.0), 0.13, 0.26),
    ];
    for (cx, cy, col, amp, rad) in SPOTS {
        let dx = (u - cx) * 1.7; // по ширине окно заметно шире высоты
        let dy = v - cy;
        let d2 = dx * dx + dy * dy;
        let k = (-d2 / (2.0 * rad * rad)).exp() * amp;
        *r += col.0 * k;
        *g += col.1 * k;
        *b += col.2 * k;
    }
}

#[inline]
fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Аддитивное добавление цвета с весом к пикселю кадра
#[inline]
fn splat(out: &mut [u32], w: i32, x: i32, y: i32, c: (f32, f32, f32)) {
    if x < 0 || y < 0 || x >= w || y >= (out.len() as i32 / w) {
        return;
    }
    let i = (y * w + x) as usize;
    if i >= out.len() {
        return;
    }
    let d = out[i];
    let r = (((d >> 16) & 0xFF) as f32 + c.0).min(255.0) as u32;
    let g = (((d >> 8) & 0xFF) as f32 + c.1).min(255.0) as u32;
    let b = ((d & 0xFF) as f32 + c.2).min(255.0) as u32;
    out[i] = r << 16 | g << 8 | b;
}

impl Space {
    pub fn new() -> Self {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut stars = Vec::with_capacity(STAR_N);
        for _ in 0..STAR_N {
            stars.push(spawn(&mut rng, true));
        }
        // фиксированные «мерцающие» звёзды далёкого поля
        let mut trng = Rng(0xC0FF_EE15_600D_1234);
        let mut twinkles = Vec::with_capacity(64);
        for _ in 0..64 {
            twinkles.push(Twinkle {
                x: trng.unit(),
                y: trng.unit(),
                ph: trng.unit() * 6.2831853,
                tw: 1.3 + trng.unit() * 2.6,
                warm: trng.next() % 5 == 0,
            });
        }
        Space { stars, twinkles, t: 0.0, last: Instant::now(), rng }
    }

    /// Статичный базис космо-фона (детерминированный): вертикальный глубокий градиент,
    /// туманности, далёкие звёзды, чёрная дыра в точке схода по центру.
    pub fn base(w: i32, h: i32) -> Vec<u32> {
        let (w, h) = (w.max(1), h.max(1));
        let n = (w * h) as usize;
        let mut out = vec![0u32; n];
        // 1) градиент: глубокий индиго сверху → почти чёрная бездна снизу
        let (top, bot) = ((15.0, 17.0, 32.0), (2.0, 2.0, 9.0));
        for y in 0..h {
            let t = y as f32 / (h - 1).max(1) as f32;
            let e = t * t * (3.0 - 2.0 * t);
            let br = top.0 + (bot.0 - top.0) * e;
            let bgc = top.1 + (bot.1 - top.1) * e;
            let bb = top.2 + (bot.2 - top.2) * e;
            let row = (y * w) as usize;
            for x in 0..w {
                let (mut r, mut g, mut b) = (br, bgc, bb);
                nebula(x as f32 / w as f32, y as f32 / h as f32, &mut r, &mut g, &mut b);
                out[row + x as usize] = pack(r, g, b);
            }
        }
        // 2) далёкие неподвижные звёзды (1px, разная яркость и оттенок)
        let mut rng = Rng(0x51F1_5EE5_1234_ABCD);
        for _ in 0..340 {
            let x = rng.range(w);
            let y = rng.range(h);
            let a = rng.unit();
            let i = (y * w + x) as usize;
            let c = match rng.next() % 10 {
                0 => (170, 190, 255),
                1 => (255, 214, 170),
                _ => (235, 238, 255),
            };
            out[i] = add(out[i], rgb_u32(c.0, c.1, c.2), 0.25 + a * 0.6);
            // изредка — двухпиксельная звёздочка
            if a > 0.93 && x + 1 < w {
                out[i + 1] = add(out[i + 1], rgb_u32(c.0, c.1, c.2), 0.35 * a);
            }
        }
        // 3) чёрная дыра
        draw_black_hole(&mut out, w, h);
        out
    }

    /// Движение звёзд на игрока; рисует их поверх базиса прямо в кадр.
    pub fn draw_flying(&mut self, buf: &mut [u32], w: i32, h: i32) {
        if w <= 0 || h <= 0 || buf.len() < (w * h) as usize {
            return;
        }
        let dt = self.last.elapsed().as_secs_f32().clamp(0.008, 0.05);
        self.last = Instant::now();
        self.t += dt;
        // далёкие звёзды: стоят на месте, мерцают (дыхание яркости)
        for tw in &self.twinkles {
            let a = (self.t * tw.tw + tw.ph).sin();
            if a <= 0.35 {
                continue;
            }
            let k = ((a - 0.35) / 0.65).powi(2);
            let x = (tw.x * w as f32) as i32;
            let y = (tw.y * h as f32) as i32;
            let c = if tw.warm {
                (255.0 * k, 226.0 * k, 178.0 * k)
            } else {
                (238.0 * k, 240.0 * k, 255.0 * k)
            };
            splat(buf, w, x, y, c);
            if k > 0.62 {
                // у самых ярких — крестик-блик
                splat(buf, w, x - 1, y, (c.0 * 0.4, c.1 * 0.4, c.2 * 0.4));
                splat(buf, w, x + 1, y, (c.0 * 0.4, c.1 * 0.4, c.2 * 0.4));
                splat(buf, w, x, y - 1, (c.0 * 0.4, c.1 * 0.4, c.2 * 0.4));
                splat(buf, w, x, y + 1, (c.0 * 0.4, c.1 * 0.4, c.2 * 0.4));
            }
        }
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.40);
        let f = (w.min(h) as f32) * 0.58;
        for k in 0..self.stars.len() {
            let mut s = self.stars[k];
            let z0 = s.z.max(0.055);
            // ближние звёзды приближаются быстрее (перспективное ускорение)
            let vz = 0.09 + 0.15 * (1.0 - z0);
            s.z -= vz * dt;
            if s.z <= 0.055 {
                self.stars[k] = spawn(&mut self.rng, false);
                continue;
            }
            let proj = |zz: f32| -> (f32, f32) { (cx + s.x * f / zz, cy + s.y * f / zz) };
            let (sx, sy) = proj(s.z);
            let (px, py) = proj(z0);
            if sx < -6.0 || sy < -6.0 || sx >= w as f32 + 6.0 || sy >= h as f32 + 6.0 {
                self.stars[k] = spawn(&mut self.rng, false);
                continue;
            }
            // мерцание: лёгкое синусное дрожание яркости — звёзды «живут»
            let tw = 0.80 + 0.20 * (self.t * s.tw + s.ph).sin();
            let bright = ((1.0 - s.z).powf(2.15) * 0.85 + 0.15) * tw;
            let tint = match s.kind {
                1 => (176.0, 200.0, 255.0),
                2 => (255.0, 222.0, 170.0),
                3 => (255.0, 158.0, 120.0),
                _ => (240.0, 242.0, 255.0),
            };
            let col = (tint.0 * bright, tint.1 * bright, tint.2 * bright);
            // след (откуда прилетела)
            let (dx, dy) = (sx - px, sy - py);
            let seg = (dx * dx + dy * dy).sqrt();
            if seg > 0.6 {
                let steps = (seg.min(16.0) as i32).clamp(1, 16);
                for i in 1..=steps {
                    let t = i as f32 / steps as f32;
                    let x = (px + dx * t) as i32;
                    let y = (py + dy * t) as i32;
                    splat(buf, w, x, y, (col.0 * 0.30 * t, col.1 * 0.30 * t, col.2 * 0.30 * t));
                }
            }
            // голова звезды
            let x = sx as i32;
            let y = sy as i32;
            splat(buf, w, x, y, col);
            if s.z < 0.34 {
                // мягкое тельце 2px
                splat(buf, w, x + 1, y, (col.0 * 0.55, col.1 * 0.55, col.2 * 0.55));
                splat(buf, w, x, y + 1, (col.0 * 0.55, col.1 * 0.55, col.2 * 0.55));
            }
            if s.z < 0.16 {
                // у самой близкой — крестообразные лучи
                let ray = col.0 * 0.5;
                for d in 1..=3 {
                    let fall = 1.0 - d as f32 / 4.0;
                    splat(buf, w, x - d, y, (ray * fall, col.1 * 0.5 * fall, col.2 * 0.5 * fall));
                    splat(buf, w, x + d, y, (ray * fall, col.1 * 0.5 * fall, col.2 * 0.5 * fall));
                    splat(buf, w, x, y - d, (ray * fall, col.1 * 0.5 * fall, col.2 * 0.5 * fall));
                    splat(buf, w, x, y + d, (ray * fall, col.1 * 0.5 * fall, col.2 * 0.5 * fall));
                }
            }
            self.stars[k] = s;
        }
    }
}

#[inline]
fn rgb_u32(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// Чёрная дыра: ореол → аккреционный диск (аддитивно) → тень → фотонное кольцо → дуги
fn draw_black_hole(out: &mut [u32], w: i32, h: i32) {
    let (wf, hf) = (w as f32, h as f32);
    let cx = wf * 0.5;
    let cy = hf * 0.40;
    let rr = wf.min(hf) * 0.155; // радиус тени
    let span = (rr * 3.1) as i32;
    let x0 = (cx as i32 - span).max(0);
    let y0 = (cy as i32 - span).max(0);
    let x1 = (cx as i32 + span).min(w - 1);
    let y1 = (cy as i32 + span).min(h - 1);

    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let r = (dx * dx + dy * dy).sqrt() / rr;
            if r > 3.05 {
                continue;
            }
            let ang = dy.atan2(dx);
            let mut add_r = 0.0f32;
            let mut add_g = 0.0f32;
            let mut add_b = 0.0f32;

            // 1) ореол — холодное синевато-фиолетовое свечение вокруг
            if r > 0.9 {
                let k = (-(r - 0.9) * 1.55).exp() * 0.42;
                add_r += 62.0 * k;
                add_g += 74.0 * k;
                add_b += 128.0 * k;
            }

            // 2) аккреционный диск (сплюснут по вертикали)
            let sq = 0.36f32;
            let yd = dy / sq;
            let rd = (dx * dx + yd * yd).sqrt() / rr;
            if rd > 0.68 && rd < 1.66 {
                let angd = yd.atan2(dx);
                let prof = ((1.66 - rd) / 0.98).powf(1.45).clamp(0.0, 1.3);
                let turb = 0.78 + 0.22 * (angd * 6.0 + rd * 9.0 + 0.8 * (angd * 3.0 + rd * 17.0).sin()).sin()
                    + 0.09 * (angd * 13.0 + rd * 24.0).sin();
                // допплер: левая сторона (приближение) заметно ярче правой
                let dc = angd.cos();
                let dop = 1.0 + 0.78 * (-dc).max(0.0).powf(1.6) - 0.40 * dc.max(0.0).powf(1.6);
                let edge = smoothstep(0.68, 0.80, rd) * (1.0 - smoothstep(1.34, 1.66, rd));
                let t = ((rd - 0.68) / 0.98).clamp(0.0, 1.0);
                // внутренний край бело-золотой → оранжевый → тёмный ember на краю
                let (cr, cg, cb) = if t < 0.16 {
                    let k = t / 0.16;
                    (255.0, 247.0 - 66.0 * k, 214.0 - 112.0 * k)
                } else if t < 0.48 {
                    let k = (t - 0.16) / 0.32;
                    (255.0, 181.0 - 66.0 * k, 102.0 - 48.0 * k)
                } else {
                    let k = (t - 0.48) / 0.52;
                    (233.0 - 102.0 * k, 115.0 - 62.0 * k, 54.0 - 28.0 * k)
                };
                let b = prof * turb * dop * edge * 1.5;
                add_r += cr * b;
                add_g += cg * b;
                add_b += cb * b;
            }

            let i = (y * w + x) as usize;
            let cur = out[i];
            let cr8 = ((cur >> 16) & 0xFF) as f32 + add_r;
            let cg8 = ((cur >> 8) & 0xFF) as f32 + add_g;
            let cb8 = (cur & 0xFF) as f32 + add_b;
            // 3) тень: диск чернее черного, с фиолетовым ободком по кромке
            if r <= 0.86 {
                let rim = smoothstep(0.68, 0.86, r);
                out[i] = pack(
                    2.0 + 34.0 * rim,
                    2.0 + 28.0 * rim,
                    8.0 + 46.0 * rim,
                );
                continue;
            }
            let mut col = pack(cr8, cg8, cb8);
            // 4) фотонное кольцо — тонкая ослепительная нить по краю тени
            let ring = (-((r - 0.90) / 0.026).powi(2)).exp();
            if ring > 0.03 {
                let boost = 1.15 + 0.45 * (-ang.cos()).max(0.0) + 0.15 * (ang.sin()).abs();
                col = add(col, rgb_u32(255, 246, 224), (ring * boost).min(1.6));
            }
            // 5) верхняя дуга линзы (свет диска, загнутый над тенью)
            if dy < 0.0 && r > 0.96 && r < 1.24 {
                let arc = (-((r - 1.06) / 0.045).powi(2)).exp();
                let facing = (1.0 - ((ang + std::f32::consts::FRAC_PI_2).abs() / (std::f32::consts::FRAC_PI_2))).clamp(0.0, 1.0);
                col = add(col, rgb_u32(206, 220, 255), arc * facing * 0.5);
            }
            // 6) нижний полумесяц (свет диска, выступающий из-за тени снизу)
            if dy > 0.0 && r > 0.84 && r < 1.12 {
                let arc = (-((r - 0.975) / 0.05).powi(2)).exp();
                let facing = (1.0 - ((ang - std::f32::consts::FRAC_PI_2).abs() / (std::f32::consts::FRAC_PI_2))).clamp(0.0, 1.0);
                col = add(col, rgb_u32(255, 204, 140), arc * facing * 0.9);
            }
            out[i] = col;
        }
    }
}
