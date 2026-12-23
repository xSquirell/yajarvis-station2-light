use crate::panel::{Frame, DARK};
use serde_json::Value;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Builtin,
    Custom,
    Profile(usize),
    Unbound,
}
impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Self::Builtin => "встроенное слово",
            Self::Custom => "свои слова",
            Self::Profile(_) => "цвет профиля",
            Self::Unbound => "профиль пока неизвестен",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Hear,
    Wait,
    Talk,
    Error,
}
#[derive(Clone, Copy, PartialEq)]
enum Style {
    Animated,
    Glow,
    Logo,
    Still,
}
type Color = [f32; 4];
const RED: Color = [1., 0., 0., 0.];
const GREEN: Color = [0., 1., 0., 0.];
const BLUE: Color = [0., 0., 1., 0.];
const VIOLET: Color = [0.55, 0., 1., 0.];
const SKY: Color = [0., 0.48, 1., 0.];
const WHITE: Color = [0., 0., 0., 1.];
fn palette(v: &Value) -> Option<Color> {
    Some(match v.as_str()? {
        "Фиолетовый" => VIOLET,
        "Голубой" => SKY,
        "Бирюзовый" => [0., 1., 0.53, 0.],
        "Синий" => BLUE,
        "Зелёный" => GREEN,
        "Янтарный" => [1., 0.25, 0., 0.],
        "Розовый" => [1., 0.01, 0.27, 0.],
        "Белый" => WHITE,
        _ => return None,
    })
}

// A display label only, not a credential. FNV-1a keeps the code stable
// across updates and architectures without displaying a raw profile ID.
pub fn profile_code(id: &str) -> Option<u32> {
    if id.trim().is_empty() || id.len() > 256 {
        return None;
    }
    Some(id.bytes().fold(0x811c9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x01000193)
    }))
}
pub fn format_code(code: u32) -> String {
    format!("{:04X}-{:04X}", code >> 16, code & 0xffff)
}
fn parse_code(raw: &str) -> Option<u32> {
    if raw.len() > 40 {
        return None;
    }
    let digits: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(&digits, 16).ok()
}
pub const MAX_PROFILES: usize = 16;

pub struct Settings {
    pub auto: bool,
    builtin: Color,
    custom: Color,
    profiles: Vec<(u32, Color)>,
    pub skipped: usize,
    power: u8,
    night: bool,
    style: Style,
}
impl Settings {
    pub fn from(v: &Value) -> Self {
        let mut profiles = Vec::new();
        let rows = v["profiles"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        for row in rows.iter().take(MAX_PROFILES) {
            let Some(code) = row["code"].as_str().and_then(parse_code) else {
                continue;
            };
            let Some(tone) = palette(&row["tone"]) else {
                continue;
            };
            if !profiles.iter().any(|(known, _)| *known == code) {
                profiles.push((code, tone));
            }
        }
        Self {
            skipped: rows.len() - profiles.len(),
            profiles,
            auto: v["automatic"].as_bool().unwrap_or(false),
            // YaJarvis merges new defaults with the keys saved by 0.1.0.
            // Legacy keys are read only as fallbacks for "Авто".
            builtin: palette(&v["builtin"])
                .or_else(|| palette(&v["alice"]))
                .unwrap_or(VIOLET),
            custom: palette(&v["custom"])
                .or_else(|| palette(&v["oleg"]))
                .unwrap_or(SKY),
            power: match v["level"].as_str().unwrap_or("") {
                "Минимальная" => 4,
                "Низкая" => 9,
                "Повышенная" => 30,
                _ => 16,
            },
            night: v["night"].as_bool().unwrap_or(false),
            style: match v["style"].as_str().unwrap_or("") {
                "Мягкое свечение" => Style::Glow,
                "Только логотип" => Style::Logo,
                "Без движения" => Style::Still,
                _ => Style::Animated,
            },
        }
    }
    pub fn assigned(&self, code: u32) -> Option<Group> {
        self.profiles
            .iter()
            .position(|(id, _)| *id == code)
            .map(Group::Profile)
    }
    fn color(&self, p: Group) -> Color {
        match p {
            Group::Builtin => self.builtin,
            Group::Custom => self.custom,
            Group::Profile(i) => self.profiles.get(i).map_or(WHITE, |item| item.1),
            Group::Unbound => WHITE,
        }
    }
    fn intensity(&self, local_hour: u8, manual: bool) -> f32 {
        if self.night && !manual && !(8..23).contains(&local_hour) {
            4.
        } else {
            self.power as f32
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Sample(Group),
    Rgb,
    Demo,
    Dialog(Group, Phase),
}
impl Show {
    pub fn manual(self) -> bool {
        !matches!(self, Self::Dialog(..))
    }
    pub fn duration(self) -> u64 {
        match self {
            Self::Sample(_) => 2000,
            Self::Rgb => 3000,
            Self::Demo => 9000,
            Self::Dialog(_, Phase::Error) => 750,
            Self::Dialog(_, Phase::Hear) => 30_000,
            Self::Dialog(_, Phase::Wait | Phase::Talk) => 90_000,
        }
    }
}

// Measured layout https://hackbuiltin.me/devices/station-2/#led
// Rows alternate 7 and 8 emitters. The centre has a square cutout and a 2x2 logo.
pub fn xy(i: usize) -> (i16, i16) {
    fn row(k: usize) -> (i16, i16) {
        let n = (k % 15) as i16;
        let y = 2 * (k / 15) as i16;
        if n < 7 {
            (-6 + 2 * n, y)
        } else {
            (-7 + 2 * (n - 7), y + 1)
        }
    }
    match i {
        0..=36 => {
            let (x, y) = row(i);
            (x, y - 6)
        }
        37..=46 => [
            (-7, -1),
            (-5, -1),
            (5, -1),
            (7, -1),
            (-6, 0),
            (6, 0),
            (-7, 1),
            (-5, 1),
            (5, 1),
            (7, 1),
        ][i - 37],
        47..=83 => {
            let (x, y) = row(i - 47);
            (x, y + 2)
        }
        84..=87 => [(1, 1), (-1, 1), (-1, -1), (1, -1)][i - 84],
        _ => (0, 0),
    }
}
pub struct Renderer {
    points: [(f32, f32); 88],
}
impl Renderer {
    pub fn new() -> Self {
        Self {
            points: std::array::from_fn(|i| {
                let (x, y) = xy(i);
                let u = x as f32 / 7.;
                let v = y as f32 / 6.;
                ((u * u + v * v).sqrt(), v.atan2(u))
            }),
        }
    }
    pub fn frame(&self, cfg: &Settings, show: Show, ms: u64, local_hour: u8) -> Frame {
        let level = cfg.intensity(local_hour, show.manual());
        let (tone, state, elapsed, uniform) = match show {
            Show::Sample(person) => (cfg.color(person), Phase::Hear, ms, true),
            Show::Rgb => (
                [RED, GREEN, BLUE][(ms / 1000).min(2) as usize],
                Phase::Hear,
                ms,
                true,
            ),
            Show::Demo => {
                let part = ms % 4500;
                let who = if ms < 4500 {
                    Group::Builtin
                } else {
                    Group::Custom
                };
                let (p, t) = match part {
                    0..=1499 => (Phase::Hear, part),
                    1500..=2999 => (Phase::Wait, part - 1500),
                    _ => (Phase::Talk, part - 3000),
                };
                (cfg.color(who), p, t, false)
            }
            Show::Dialog(who, p) => (
                if p == Phase::Error {
                    RED
                } else {
                    cfg.color(who)
                },
                p,
                ms,
                false,
            ),
        };
        let sec = elapsed as f32 / 1000.;
        let mut pixels = DARK;
        let pulse = |period: f32| 0.5 + 0.5 * (TAU * sec / period).cos();
        for (i, &(radius, angle)) in self.points.iter().enumerate() {
            let logo = i >= 84;
            let fraction = if uniform {
                1.
            } else if cfg.style == Style::Logo && !logo {
                0.
            } else if state == Phase::Error {
                (1. - sec / 0.75).clamp(0., 1.)
            } else if cfg.style == Style::Still {
                1.
            } else if cfg.style != Style::Animated || logo {
                match state {
                    Phase::Hear => 0.62 + 0.38 * pulse(2.4),
                    Phase::Wait => 0.25 + 0.70 * pulse(1.35),
                    _ => 0.35 + 0.65 * pulse(0.80),
                }
            } else {
                match state {
                    Phase::Hear => {
                        let spread = (sec * 4.5 - 0.7 * radius + 0.3).clamp(0.14, 1.);
                        spread * (0.68 + 0.32 * pulse(2.4)) * (1. - 0.19 * radius)
                    }
                    Phase::Wait => {
                        let lobe = 0.5 + 0.5 * (angle + TAU * (0.25 - sec / 1.5)).cos();
                        0.095 + 0.905 * lobe.powi(4)
                    }
                    _ => 0.26 + 0.74 * (0.5 + 0.5 * (TAU * (sec / 0.89 - radius * 0.52)).cos()),
                }
            };
            for (dst, channel) in pixels[i * 4..i * 4 + 4].iter_mut().zip(tone) {
                *dst = (level * channel * fraction).round().clamp(0., 30.) as u8;
            }
        }
        pixels
    }
}
