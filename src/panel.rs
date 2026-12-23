//! An 89-pixel RGBW framebuffer. No arbitrary paths, shell, or system configuration.
use std::fs::{read_to_string, File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};

pub const N: usize = 89;
pub type Frame = [u8; N * 4];
pub const DARK: Frame = [0; N * 4];
pub const PANEL_END: usize = 84 * 4;
pub const VISIBLE_END: usize = 88 * 4;
pub const SYS: &str = "/sys/class/graphics/fb0";
const SPEC: [(&str, &str); 4] = [
    ("name", "YNDX LED screen"),
    ("virtual_size", "89,1"),
    ("stride", "356"),
    ("bits_per_pixel", "32"),
];

pub fn verify(mut lookup: impl FnMut(&str) -> std::io::Result<String>) -> Result<(), String> {
    for (attr, expected) in SPEC {
        let v = lookup(attr)
            .map_err(|e| format!("Не удалось прочитать fb0/{attr} ({e}). Записи не было."))?;
        if v.trim() != expected {
            return Err(format!(
                "У fb0 не совпадает {attr}. Ожидалось {expected}. Запись запрещена."
            ));
        }
    }
    Ok(())
}

pub trait Bus {
    fn open(&mut self) -> Result<(), String>;
    fn read(&mut self) -> Result<Frame, String>;
    fn write(&mut self, data: &Frame) -> Result<(), String>;
    fn close(&mut self);
}
#[derive(Default)]
pub struct SystemBus(Option<File>);
impl SystemBus {
    fn file(&mut self) -> Result<&mut File, String> {
        self.0.as_mut().ok_or_else(|| "Панель закрыта.".into())
    }
}
impl Bus for SystemBus {
    fn open(&mut self) -> Result<(), String> {
        if self.0.is_some() {
            return Ok(());
        }
        verify(|key| read_to_string(format!("{SYS}/{key}")))?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open("/dev/fb0")
            .map_err(|e| format!("Нет доступа к /dev/fb0 ({e})."))?;
        let meta = file
            .metadata()
            .map_err(|e| format!("Проверка fb0 завершилась ошибкой ({e})."))?;
        if !meta.file_type().is_char_device()
            || libc::major(meta.rdev()) != 29
            || libc::minor(meta.rdev()) != 0
        {
            return Err("Неожиданный тип или номер устройства fb0. Запись запрещена.".into());
        }
        self.0 = Some(file);
        Ok(())
    }
    fn read(&mut self) -> Result<Frame, String> {
        let f = self.file()?;
        let mut bytes = DARK;
        f.rewind()
            .and_then(|_| f.read_exact(&mut bytes))
            .map_err(|e| format!("Ошибка чтения кадра fb0 ({e})."))?;
        Ok(bytes)
    }
    fn write(&mut self, data: &Frame) -> Result<(), String> {
        let f = self.file()?;
        f.rewind()
            .and_then(|_| f.write_all(data))
            .map_err(|e| format!("Не удалось передать кадр на панель ({e})."))
    }
    fn close(&mut self) {
        self.0 = None;
    }
}

pub struct Display<B: Bus> {
    pub bus: B,
    own: Option<Frame>,
}
impl<B: Bus> Display<B> {
    pub fn new(bus: B) -> Self {
        Self { bus, own: None }
    }
    pub fn probe(&mut self) -> Result<bool, String> {
        self.bus.open()?;
        let current = self.bus.read();
        if self.own.is_none() {
            self.bus.close();
        }
        current.map(|data| {
            data[..VISIBLE_END].iter().all(|v| *v == 0) || self.own.as_ref() == Some(&data)
        })
    }
    // A snapshot is not a lock. Never start over a lit panel. If another writer
    // changes one zone, remove only unchanged output that belongs to us.
    fn release_matching(&mut self, mut now: Frame, our: &Frame) -> Result<(), String> {
        let before = now;
        for region in [0..PANEL_END, PANEL_END..VISIBLE_END] {
            if now[region.clone()] == our[region.clone()] {
                now[region].fill(0);
            }
        }
        if now != before {
            self.bus.write(&now)?;
        }
        Ok(())
    }
    pub fn draw(&mut self, mut data: Frame) -> Result<(), String> {
        self.bus.open()?;
        let current = self.bus.read()?;
        if let Some(ours) = self.own {
            if current[..VISIBLE_END] != ours[..VISIBLE_END] {
                self.release_matching(current, &ours)?;
                self.own = None;
                self.bus.close();
                return Err("Другой процесс изменил панель. Подсветка остановлена.".into());
            }
        } else if current[..VISIBLE_END].iter().any(|v| *v != 0) {
            self.bus.close();
            return Err(
                "На панели уже есть изображение. Дождитесь, пока она погаснет, и повторите тест."
                    .into(),
            );
        }
        // Unused fifth logo position belongs to the device.
        data[VISIBLE_END..].copy_from_slice(&current[VISIBLE_END..]);
        if current != data {
            self.bus.write(&data)?;
        }
        self.own = Some(data);
        Ok(())
    }
    pub fn stop(&mut self) -> Result<(), String> {
        if let Some(own) = self.own {
            let now = self.bus.read()?;
            self.release_matching(now, &own)?;
            self.own = None;
        }
        self.bus.close();
        Ok(())
    }
    pub fn is_active(&self) -> bool {
        self.own.is_some()
    }
}
impl<B: Bus> Drop for Display<B> {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
