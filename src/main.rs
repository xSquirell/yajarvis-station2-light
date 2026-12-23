//! Standalone YaJarvis API 1. Only stdout is the plugin protocol.
//! No network, microphone, logging, shell or access to the user's settings files.
mod controller;
mod light;
mod panel;

use controller::App;
use panel::{Bus, SystemBus};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, RecvTimeoutError},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX: usize = 4 << 20;
static STOP: AtomicBool = AtomicBool::new(false);
extern "C" fn on_exit(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn recv(input: &mut impl Read) -> io::Result<Value> {
    let mut prefix = [0; 4];
    input.read_exact(&mut prefix)?;
    let len = u32::from_le_bytes(prefix) as usize;
    if !(1..=MAX).contains(&len) {
        return Err(io::Error::other("invalid frame length"));
    }
    let mut data = vec![0; len];
    input.read_exact(&mut data)?;
    serde_json::from_slice(&data).map_err(io::Error::other)
}
fn send(w: &mut impl Write, body: &Value) -> io::Result<()> {
    let b = serde_json::to_vec(body).map_err(io::Error::other)?;
    if b.len() > MAX {
        return Err(io::Error::other("reply too large"));
    }
    w.write_all(&(b.len() as u32).to_le_bytes())?;
    w.write_all(&b)?;
    w.flush()
}
fn hour() -> u8 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    ((seconds / 3600 + 3) % 24) as u8
}

// None means stop the process, without replying to shutdown.
fn route<B: Bus>(
    app: &mut App<B>,
    ready: &mut bool,
    call: &Value,
    now: u64,
    h: u8,
) -> Option<Value> {
    let method = call["method"].as_str().unwrap_or("");
    let params = &call["params"];
    if method == "shutdown" {
        return None;
    }
    if !*ready {
        if method != "init" || params["api"] != 1 {
            return Some(json!({"error":"Нужен YaJarvis с API 1."}));
        }
        if params["info"]["model"] != "station2" {
            return Some(
                json!({"error":"Этот плагин предназначен только для Станции 2 (station2)."}),
            );
        }
        app.configure(&params["settings"], now);
        *ready = true;
        return Some(json!({"result":{"api":1,"tools":[]}}));
    }
    let body = match method {
        "configure" => {
            app.configure(params, now);
            json!({"result":null})
        }
        "event" => {
            app.event(params, now, h);
            json!({"result":null})
        }
        "panel.action" => match app.action(params["action"].as_str().unwrap_or(""), now, h) {
            Ok(msg) => json!({"result":{"message":msg}}),
            Err(e) => json!({"error":e}),
        },
        _ => json!({"error":"Неизвестный метод плагина."}),
    };
    Some(body)
}

fn serve<B: Bus>(bus: B, rx: mpsc::Receiver<Value>, out: &mut impl Write) -> io::Result<()> {
    let start = Instant::now();
    let mut app = App::new(bus);
    let mut ready = false;
    let result = loop {
        if STOP.load(Ordering::Relaxed) {
            break Ok(());
        }
        let now = start.elapsed().as_millis() as u64;
        let _ = app.tick(now, hour());
        match rx.recv_timeout(Duration::from_millis(app.wait_ms(now))) {
            Ok(v) => {
                let t = start.elapsed().as_millis() as u64;
                let Some(reply) = route(&mut app, &mut ready, &v, t, hour()) else {
                    break Ok(());
                };
                if let Err(e) = send(out, &reply) {
                    break Err(e);
                }
                if !ready {
                    break Ok(());
                }
            }
            Err(RecvTimeoutError::Disconnected) => break Ok(()),
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    app.shutdown();
    result
}

fn main() -> io::Result<()> {
    // Only the main thread touches fb0. A partial input frame can't freeze a
    // running test or prevent its timeout. No detached lighting worker.
    unsafe {
        libc::signal(libc::SIGTERM, on_exit as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_exit as libc::sighandler_t);
    }
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("input".into())
        .spawn(move || {
            let mut r = io::stdin().lock();
            while let Ok(call) = recv(&mut r) {
                let done = call["method"] == "shutdown";
                if tx.send(call).is_err() || done {
                    break;
                }
            }
        })?;
    serve(SystemBus::default(), rx, &mut io::stdout().lock())
}

#[cfg(test)]
mod tests;
