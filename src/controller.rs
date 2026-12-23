use crate::light::{
    format_code, profile_code, Group, Phase, Renderer, Settings, Show, MAX_PROFILES,
};
use crate::panel::{Bus, Display};
use serde_json::Value;

pub type Msg = Result<String, String>;

// Remember only the last few activation sources. Keep personal overrides
// out of this cache so removing a row takes effect immediately.
#[derive(Default)]
struct Recent(Vec<(u32, Group)>);
impl Recent {
    fn identify(&mut self, source: &str, code: Option<u32>) -> Group {
        let explicit = match source {
            "алиса" | "alice" | "яндекс" | "yandex" => Group::Builtin,
            "слово" => Group::Custom,
            _ => Group::Unbound,
        };
        let Some(key) = code else {
            return explicit;
        };
        if explicit != Group::Unbound {
            self.0.retain(|(k, _)| *k != key);
            self.0.insert(0, (key, explicit));
            self.0.truncate(MAX_PROFILES);
            return explicit;
        }
        self.0
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(Group::Unbound, |p| p.1)
    }
}
#[derive(Clone, Copy)]
struct Playing {
    scene: Show,
    start: u64,
    next: u64,
}

pub struct App<B: Bus> {
    pub display: Display<B>,
    cfg: Settings,
    renderer: Renderer,
    recent: Recent,
    profile: Option<String>,
    last_group: Group,
    last_code: Option<u32>,
    last_event: &'static str,
    last_problem: Option<String>,
    playing: Option<Playing>,
    fresh_only: bool,
    retry: Option<(u8, u64)>,
}

impl<B: Bus> App<B> {
    pub fn new(bus: B) -> Self {
        Self {
            display: Display::new(bus),
            cfg: Settings::from(&Value::Null),
            renderer: Renderer::new(),
            recent: Recent::default(),
            profile: None,
            last_group: Group::Unbound,
            last_code: None,
            last_event: "пока не было",
            last_problem: None,
            playing: None,
            fresh_only: false,
            retry: None,
        }
    }

    pub fn configure(&mut self, s: &Value, now: u64) {
        self.cfg = Settings::from(s);
        if !self.cfg.auto {
            self.last_code = None;
            self.recent.0.clear();
        }
        self.last_group = Group::Unbound;
        self.last_event = "жду активации";
        if self.playing.is_some() || self.display.is_active() {
            let _ = self.stop(now);
        }
        self.profile = None;
        self.fresh_only = false;
    }

    fn stop(&mut self, now: u64) -> Result<(), String> {
        self.playing = None;
        self.retry = None;
        match self.display.stop() {
            Ok(()) => Ok(()),
            Err(e) => {
                self.last_problem = Some(e.clone());
                self.retry = Some((3, now + 150));
                Err(e)
            }
        }
    }
    pub fn shutdown(&mut self) {
        self.playing = None;
        for _ in 0..3 {
            if self.display.stop().is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    pub fn wait_ms(&self, now: u64) -> u64 {
        let due = self
            .playing
            .map(|x| x.next)
            .or_else(|| self.retry.map(|r| r.1));
        due.map(|at| at.saturating_sub(now))
            .unwrap_or(1000)
            .min(1000)
    }
    // Time is monotonic. The wall clock is used only for the optional night dimmer.
    pub fn tick(&mut self, now: u64, hour: u8) -> Result<(), String> {
        if let Some((n, at)) = self.retry {
            if now >= at {
                self.retry = None;
                if let Err(e) = self.display.stop() {
                    if n > 1 {
                        self.retry = Some((n - 1, now + 180));
                    }
                    self.last_problem = Some(e.clone());
                    return Err(e);
                }
            }
        }
        let Some(p) = self.playing else { return Ok(()) };
        if now < p.next {
            return Ok(());
        }
        let age = now.saturating_sub(p.start);
        if age >= p.scene.duration() {
            return self.stop(now);
        }
        let frame = self.renderer.frame(&self.cfg, p.scene, age, hour);
        if let Err(e) = self.display.draw(frame) {
            let _ = self.stop(now);
            self.last_problem = Some(e.clone());
            self.fresh_only = true;
            return Err(e);
        }
        self.playing = Some(Playing {
            next: (now + 50).min(p.start + p.scene.duration()),
            ..p
        });
        Ok(())
    }

    fn start(&mut self, scene: Show, now: u64, hour: u8) -> Result<(), String> {
        if self.retry.is_some() {
            self.stop(now)?;
        }
        self.playing = Some(Playing {
            scene,
            start: now,
            next: now,
        });
        self.last_problem = None;
        self.tick(now, hour)
    }

    pub fn action(&mut self, id: &str, now: u64, hour: u8) -> Msg {
        match id {
            "check" => {
                let ready = self.display.probe()?;
                if !ready {
                    return Ok("Параметры верны, но на панели уже есть изображение. Тест лучше повторить после его выключения.".to_string());
                }
                Ok("Станция 2. Панель RGBW 89 × 1, 32 бита. Кадр 356 байт прочитан. Нажмите «Встроенное слово» и проверьте свечение на колонке.".into())
            }
            "profile-code" => {
                if !self.cfg.auto {
                    return Ok(
                        "Включите подсветку диалога, сохраните настройки и позовите помощника."
                            .into(),
                    );
                }
                let Some(code) = self.last_code else {
                    return Ok(
                        "Пока нет кода. Позовите помощника, дождитесь ответа и повторите.".into(),
                    );
                };
                let help = if self.cfg.assigned(code).is_some() {
                    "В таблице уже есть цвет для этого профиля."
                } else {
                    "Вставьте код в «Цвета помощников», выберите цвет и сохраните настройки."
                };
                Ok(format!(
                    "{} — последний активный профиль. {help}",
                    format_code(code)
                ))
            }
            "status" => {
                let mode = if self.cfg.auto {
                    "включена"
                } else {
                    "выключена"
                };
                let state = if self.playing.is_some() {
                    "идёт показ"
                } else {
                    "показ остановлен"
                };
                let details = self
                    .last_problem
                    .as_deref()
                    .unwrap_or("Ошибок вывода не зафиксировано.");
                let warning = if self.cfg.skipped > 0 {
                    format!(
                        " Пропущено строк в таблице цветов — {}. Проверьте коды, цвета и повторы.",
                        self.cfg.skipped
                    )
                } else {
                    String::new()
                };
                Ok(format!(
                    "Подсветка диалога {mode}, {state}. Последнее событие — {} ({}). {details}{warning}",
                    self.last_event,
                    self.last_group.label()
                ))
            }
            "off" => {
                self.profile = None;
                self.fresh_only = true;
                self.stop(now)?;
                Ok("Показ остановлен. Новая активация снова запустит подсветку, если она включена.".into())
            }
            _ => {
                let (scene, msg) = match id {
                    "builtin-test" => (Show::Sample(Group::Builtin), "Общий цвет встроенного слова на 2 секунды."),
                    "custom-test" => (Show::Sample(Group::Custom), "Общий цвет своих слов на 2 секунды."),
                    "rgb" => (Show::Rgb, "Красный, зелёный, синий. По секунде на каждый цвет."),
                    "demo" => (Show::Demo, "9 секунд. По очереди показаны оба общих цвета. В каждом цикле три этапа — слушаю, думаю, отвечаю."),
                    _ => return Err("Нет такой кнопки.".into()),
                };
                self.fresh_only = true;
                self.profile = None;
                self.start(scene, now, hour)?;
                Ok(msg.to_string())
            }
        }
    }

    pub fn event(&mut self, v: &Value, now: u64, hour: u8) {
        if !self.cfg.auto {
            return;
        }
        let kind = v["type"].as_str().unwrap_or("");
        let source = v["source"].as_str().unwrap_or("");
        let id = v["profile"].as_str().unwrap_or("");
        if !matches!(
            kind,
            "dialog.listening"
                | "dialog.thinking"
                | "dialog.speaking_start"
                | "dialog.speaking_end"
                | "dialog.ended"
        ) {
            return;
        }
        if id.len() > 256 {
            return;
        }
        let first = kind == "dialog.listening"
            && matches!(
                source,
                "алиса" | "alice" | "слово" | "яндекс" | "yandex" | "кнопка в настройках"
            );
        if self.playing.is_some_and(|p| p.scene.manual()) {
            return;
        }
        if self.fresh_only && !first {
            return;
        }
        if first {
            self.fresh_only = false;
        }
        // A delayed end from the previous assistant must not turn off the new one.
        if !first
            && self
                .profile
                .as_deref()
                .is_some_and(|current| !id.is_empty() && current != id)
        {
            return;
        }
        if self.profile.is_none() && kind != "dialog.listening" {
            return;
        }
        let starting = first || self.profile.is_none();
        if starting {
            self.profile = Some(id.into());
            self.last_code = profile_code(id);
        }
        let base = self.recent.identify(source, self.last_code);
        let who = self
            .last_code
            .and_then(|code| self.cfg.assigned(code))
            .unwrap_or_else(|| {
                if base == Group::Unbound && !starting && id.is_empty() {
                    self.last_group
                } else {
                    base
                }
            });
        self.last_group = who;
        let phase = match kind {
            "dialog.listening" => {
                self.last_event = "слушает";
                if !first
                    && self.playing.is_some_and(|p| {
                        matches!(p.scene, Show::Dialog(_, Phase::Hear)) && now - p.start < 1800
                    })
                {
                    return;
                }
                Phase::Hear
            }
            "dialog.thinking" => {
                // Opening a session produces a second, empty thinking event before
                // the assistant is actually ready. Keep the wake cue visible.
                if v.get("text").is_none()
                    && self.playing.is_some_and(|p| {
                        matches!(p.scene, Show::Dialog(_, Phase::Hear)) && now - p.start < 1100
                    })
                {
                    return;
                }
                self.last_event = "думает";
                Phase::Wait
            }
            "dialog.speaking_start" => {
                self.last_event = "отвечает";
                Phase::Talk
            }
            "dialog.speaking_end" => {
                self.last_event = "закончил ответ";
                let _ = self.stop(now);
                return;
            }
            "dialog.ended" => {
                self.profile = None;
                if v["reason"] == "error" {
                    self.last_event = "ошибка диалога";
                    Phase::Error
                } else {
                    self.last_event = "диалог завершён";
                    let _ = self.stop(now);
                    return;
                }
            }
            _ => return,
        };
        let _ = self.start(Show::Dialog(who, phase), now, hour);
    }
}
