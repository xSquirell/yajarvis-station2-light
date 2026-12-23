use super::*;
use light::{Group, Phase, Renderer, Settings, Show};
use panel::{Frame, DARK, PANEL_END, VISIBLE_END};
use std::collections::BTreeSet;

struct Virtual {
    bytes: Frame,
    reads: u32,
    writes: u32,
    opens: u32,
    fail_writes: u32,
    fail_reads: bool,
    record: Option<mpsc::Sender<Frame>>,
}
impl Virtual {
    fn new() -> Self {
        Self {
            bytes: DARK,
            reads: 0,
            writes: 0,
            opens: 0,
            fail_writes: 0,
            fail_reads: false,
            record: None,
        }
    }
}
impl Bus for Virtual {
    fn open(&mut self) -> Result<(), String> {
        self.opens += 1;
        Ok(())
    }
    fn read(&mut self) -> Result<Frame, String> {
        self.reads += 1;
        if self.fail_reads {
            return Err("read failed".into());
        }
        Ok(self.bytes)
    }
    fn write(&mut self, data: &Frame) -> Result<(), String> {
        if self.fail_writes > 0 {
            self.fail_writes -= 1;
            return Err("write failed".into());
        }
        assert_eq!(data.len(), 356);
        self.writes += 1;
        self.bytes = *data;
        if let Some(tx) = &self.record {
            tx.send(*data).unwrap();
        }
        Ok(())
    }
    fn close(&mut self) {}
}
fn new(auto: bool) -> App<Virtual> {
    let mut a = App::new(Virtual::new());
    a.configure(&json!({"automatic":auto}), 0);
    a
}
fn listen(a: &mut App<Virtual>, id: &str, src: &str, t: u64) {
    a.event(
        &json!({"type":"dialog.listening","profile":id,"source":src}),
        t,
        12,
    );
}
fn event(a: &mut App<Virtual>, kind: &str, id: &str, t: u64) {
    a.event(&json!({"type":kind,"profile":id}), t, 12);
}
fn sample(f: &Frame) -> [u8; 4] {
    f[84 * 4..85 * 4].try_into().unwrap()
}

#[test]
fn handshake_requires_station2_and_api1() {
    let mut a = new(false);
    let mut ready = false;
    for (model, api) in [("station3", 1), ("midi", 1), ("station2", 2), ("", 1)] {
        let r = route(
            &mut a,
            &mut ready,
            &json!({"method":"init","params":{"api":api,"info":{"model":model}}}),
            0,
            9,
        )
        .unwrap();
        assert!(r["error"].is_string());
        assert!(!ready);
    }
    assert_eq!(a.display.bus.opens, 0);
}
#[test]
fn validates_each_driver_attribute() {
    fn val(k: &str) -> String {
        match k {
            "name" => "YNDX LED screen\n",
            "virtual_size" => "89,1",
            "stride" => "356",
            "bits_per_pixel" => "32\n",
            _ => panic!(),
        }
        .into()
    }
    assert!(panel::verify(|k| Ok(val(k))).is_ok());
    for k in ["name", "virtual_size", "stride", "bits_per_pixel"] {
        assert!(panel::verify(|s| Ok(if k == s { "?".into() } else { val(s) })).is_err());
    }
    assert!(panel::verify(|_| Err(io::Error::other("missing"))).is_err());
}

#[test]
fn default_no_device_access_and_probe_no_write() {
    let mut a = new(false);
    listen(&mut a, "a", "алиса", 0);
    event(&mut a, "dialog.ended", "a", 300);
    assert_eq!(a.display.bus.opens, 0);
    a.action("check", 1000, 15).unwrap();
    assert_eq!(a.display.bus.reads, 1);
    assert_eq!(a.display.bus.writes, 0);
    assert!(a.action("unknown", 2000, 15).is_err());
    assert_eq!(a.display.bus.writes, 0);
}
#[test]
fn profile_colors_and_two_second_expiry() {
    let mut a = new(false);
    for (id, red, green) in [("builtin-test", 9, 0), ("custom-test", 0, 8)] {
        a.action(id, 100, 12).unwrap();
        assert_eq!(sample(&a.display.bus.bytes), [red, green, 16, 0]);
        a.tick(2099, 12).unwrap();
        assert_ne!(a.display.bus.bytes, DARK);
        a.tick(2100, 12).unwrap();
        assert_eq!(a.display.bus.bytes, DARK);
    }
}
#[test]
fn rgb_order_and_logo_preservation() {
    let mut a = new(false);
    a.display.bus.bytes[VISIBLE_END..].copy_from_slice(&[0x99, 1, 2, 3]);
    a.action("rgb", 0, 12).unwrap();
    for (ms, color) in [
        (0, [16, 0, 0, 0]),
        (1000, [0, 16, 0, 0]),
        (2000, [0, 0, 16, 0]),
        (3000, [0, 0, 0, 0]),
    ] {
        a.tick(ms, 12).unwrap();
        assert_eq!(sample(&a.display.bus.bytes), color);
        assert_eq!(&a.display.bus.bytes[VISIBLE_END..], &[0x99, 1, 2, 3]);
    }
}
#[test]
fn grid_has_88_unique_addresses() {
    let coords: BTreeSet<_> = (0..88).map(light::xy).collect();
    assert_eq!(coords.len(), 88);
    assert!(coords.iter().all(|(x, y)| x.abs() <= 7 && y.abs() <= 6));
    assert_eq!(light::xy(33), (0, -2));
    assert_eq!(light::xy(50), (0, 2));
    assert_eq!(light::xy(84), (1, 1));
}
#[test]
fn role_survives_ready_thinking_speech_and_late_end() {
    let mut a = new(true);
    listen(&mut a, "abc", "алиса", 0);
    let violet = a.display.bus.bytes;
    assert!(sample(&violet)[0] > 0 && sample(&violet)[1] == 0);
    event(&mut a, "dialog.thinking", "abc", 5);
    listen(&mut a, "abc", "ready", 120);
    assert_eq!(a.display.bus.bytes, violet);
    a.event(
        &json!({"type":"dialog.thinking","profile":"abc","text":"ignored"}),
        650,
        12,
    );
    assert_ne!(a.display.bus.bytes, violet);
    event(&mut a, "dialog.speaking_start", "abc", 2000);
    assert!(sample(&a.display.bus.bytes)[0] > 0);
    event(&mut a, "dialog.speaking_end", "abc", 2500);
    assert_eq!(a.display.bus.bytes, DARK);
    listen(&mut a, "abc", "after_reply", 2600);
    assert!(sample(&a.display.bus.bytes)[0] > 0);
    listen(&mut a, "def", "слово", 3000);
    let sky = a.display.bus.bytes;
    assert!(sample(&sky)[0] == 0 && sample(&sky)[1] > 0);
    event(&mut a, "dialog.ended", "abc", 3100);
    assert_eq!(a.display.bus.bytes, sky);
    event(&mut a, "dialog.ended", "def", 3200);
    assert_eq!(a.display.bus.bytes, DARK);
}
#[test]
fn user_stop_and_configuration_cancel_output() {
    let mut a = new(true);
    listen(&mut a, "p", "слово", 0);
    a.action("off", 350, 19).unwrap();
    event(&mut a, "dialog.thinking", "p", 800);
    listen(&mut a, "p", "ready", 1000);
    assert_eq!(a.display.bus.bytes, DARK);
    listen(&mut a, "p", "слово", 2700);
    assert_ne!(a.display.bus.bytes, DARK);
    a.configure(&json!({"automatic":false}), 2750);
    assert_eq!(a.display.bus.bytes, DARK);
}
#[test]
fn demo_finishes_and_ignores_external_events() {
    let mut a = new(true);
    a.action("demo", 0, 15).unwrap();
    for t in (0..9000).step_by(50) {
        event(&mut a, "dialog.ended", "abc", t);
        a.tick(t, 15).unwrap();
        let c = sample(&a.display.bus.bytes);
        assert!(if t < 4500 {
            c[0] > 0 && c[1] == 0
        } else {
            c[0] == 0 && c[1] > 0
        });
    }
    a.tick(9000, 15).unwrap();
    assert_eq!(a.display.bus.bytes, DARK);
}
#[test]
fn errors_and_lost_end_events_have_timeouts() {
    let mut a = new(true);
    listen(&mut a, "x", "слово", 100);
    a.event(
        &json!({"type":"dialog.ended","reason":"error","profile":"x"}),
        240,
        20,
    );
    assert_eq!(sample(&a.display.bus.bytes), [16, 0, 0, 0]);
    a.tick(990, 20).unwrap();
    assert_eq!(a.display.bus.bytes, DARK);
    listen(&mut a, "x", "слово", 1200);
    a.tick(31200, 12).unwrap();
    assert_eq!(a.display.bus.bytes, DARK);
    listen(&mut a, "x", "слово", 35000);
    event(&mut a, "dialog.thinking", "x", 38000);
    a.tick(128000, 12).unwrap();
    assert_eq!(a.display.bus.bytes, DARK);
}
#[test]
fn yield_on_foreign_animation_preserving_external_logo() {
    let mut a = new(false);
    a.display.bus.bytes[0] = 45;
    assert!(a.action("builtin-test", 0, 19).is_err());
    assert_eq!(a.display.bus.writes, 0);
    a.action("off", 50, 19).unwrap();
    assert_eq!(a.display.bus.bytes[0], 45);
    a.display.bus.bytes = DARK;
    a.action("custom-test", 100, 19).unwrap();
    a.display.bus.bytes[PANEL_END] = 89;
    let before = a.display.bus.bytes;
    assert!(a.tick(200, 19).is_err());
    assert_eq!(&a.display.bus.bytes[PANEL_END..], &before[PANEL_END..]);
    assert!(a.display.bus.bytes[..PANEL_END].iter().all(|v| *v == 0));
    a.tick(300, 19).unwrap();
    a.shutdown();
    assert_eq!(a.display.bus.bytes[PANEL_END], 89);
}
#[test]
fn faulty_framebuffer_and_transient_cleanup_error() {
    let mut a = new(false);
    a.display.bus.fail_reads = true;
    assert!(a.action("rgb", 0, 19).is_err());
    assert_eq!(a.display.bus.writes, 0);
    a.display.bus.fail_reads = false;
    a.display.bus.fail_writes = 1;
    assert!(a.action("rgb", 1, 19).is_err());
    a.action("rgb", 2, 19).unwrap();
    a.display.bus.fail_writes = 1;
    assert!(a.tick(3002, 19).is_err());
    a.tick(3152, 19).unwrap();
    assert_eq!(a.display.bus.bytes, DARK);
}
#[test]
fn night_and_brightness_limits() {
    let r = Renderer::new();
    for style in [
        "Анимация",
        "Мягкое свечение",
        "Только логотип",
        "Без движения",
    ] {
        let cfg = Settings::from(
            &json!({"style":style,"night":true,"level":"Повышенная","builtin":"Розовый"}),
        );
        for phase in [Phase::Hear, Phase::Wait, Phase::Talk, Phase::Error] {
            for t in [0, 150, 500, 700] {
                for h in [0, 7, 8, 16, 22, 23] {
                    let data = r.frame(&cfg, Show::Dialog(Group::Builtin, phase), t, h);
                    let limit = if (8..23).contains(&h) { 30 } else { 4 };
                    assert!(data.iter().all(|x| *x <= limit));
                    if style == "Только логотип" {
                        assert_eq!(data[..PANEL_END], DARK[..PANEL_END]);
                    }
                    assert_eq!(&data[VISIBLE_END..], &[0; 4]);
                }
            }
        }
    }
}

#[test]
fn rpc_framing_rejects_bad_lengths_and_truncation() {
    let mut buffer = vec![];
    let val =
        json!({"method":"panel.action","params":{"action":"builtin-test","step":"","value":""}});
    send(&mut buffer, &val).unwrap();
    assert_eq!(
        u32::from_le_bytes(buffer[..4].try_into().unwrap()) as usize,
        buffer.len() - 4
    );
    assert_eq!(recv(&mut buffer.as_slice()).unwrap(), val);
    for b in [
        &[0; 4][..],
        &[0xff; 4][..],
        &buffer[..buffer.len() - 1],
        &[1, 0, 0, 0, 0][..],
    ] {
        assert!(recv(&mut &b[..]).is_err());
    }
}

fn init() -> Value {
    json!({"method":"init","params":{"api":1,"info":{"model":"station2","city":"test"},"settings":{}}})
}
#[test]
fn rpc_all_buttons_and_live_changes() {
    let mut app = new(false);
    let mut ready = false;
    let answer = route(&mut app, &mut ready, &init(), 0, 1).unwrap();
    assert_eq!(answer, json!({"result":{"api":1,"tools":[]}}));
    let manifest: Value = serde_json::from_str(include_str!("../plugin.json")).unwrap();
    for x in manifest["actions"].as_array().unwrap() {
        let call =
            json!({"method":"panel.action","params":{"action":x["id"],"step":"","value":""}});
        let reply = route(&mut app, &mut ready, &call, 0, 1).unwrap();
        let size = reply["result"]["message"].as_str().unwrap().chars().count();
        assert!((1..=500).contains(&size));
        app.action("off", 0, 1).unwrap();
    }
    let conf =
        json!({"method":"configure","params":{"automatic":true,"custom":"Зелёный","night":true}});
    let ev = json!({"method":"event","params":{"type":"dialog.listening","source":"слово","profile":"ABC"}});
    for call in [conf, ev] {
        assert_eq!(
            route(&mut app, &mut ready, &call, 100, 1),
            Some(json!({"result":null}))
        );
    }
    assert_eq!(sample(&app.display.bus.bytes), [0, 4, 0, 0]);
    assert!(route(&mut app, &mut ready, &json!({"method":"shutdown"}), 110, 1).is_none());
    app.shutdown();
    assert_eq!(app.display.bus.bytes, DARK);
}
#[test]
fn shutdown_and_pipe_loss_clear_owned_frame() {
    for shutdown in [true, false] {
        let (tx, rx) = mpsc::channel();
        let (writes, frames) = mpsc::channel();
        let mut bus = Virtual::new();
        bus.record = Some(writes);
        tx.send(init()).unwrap();
        tx.send(json!({"method":"panel.action","params":{"action":"rgb"}}))
            .unwrap();
        if shutdown {
            tx.send(json!({"method":"shutdown"})).unwrap();
        }
        drop(tx);
        let mut out = vec![];
        serve(bus, rx, &mut out).unwrap();
        let mut data = out.as_slice();
        assert_eq!(recv(&mut data).unwrap()["result"]["api"], 1);
        assert!(recv(&mut data).unwrap()["result"]["message"].is_string());
        assert!(data.is_empty());
        let shown: Vec<_> = frames.iter().collect();
        assert_eq!(shown.len(), 2);
        assert_ne!(shown[0], DARK);
        assert_eq!(shown[1], DARK);
    }
}
#[test]
fn test_expires_even_without_traffic() {
    let (tx, rx) = mpsc::channel();
    let (writes, frames) = mpsc::channel();
    let mut bus = Virtual::new();
    bus.record = Some(writes);
    let handle = std::thread::spawn(move || serve(bus, rx, &mut Vec::new()));
    tx.send(init()).unwrap();
    tx.send(json!({"method":"panel.action","params":{"action":"custom-test"}}))
        .unwrap();
    assert_ne!(frames.recv_timeout(Duration::from_secs(2)).unwrap(), DARK);
    let now = Instant::now();
    assert_eq!(frames.recv_timeout(Duration::from_secs(4)).unwrap(), DARK);
    assert!(now.elapsed() > Duration::from_millis(1700));
    drop(tx);
    handle.join().unwrap().unwrap();
}

fn code_for(id: &str) -> String {
    light::format_code(light::profile_code(id).unwrap())
}

#[test]
fn upgrade_with_new_defaults_keeps_both_legacy_colors_until_changed() {
    let manifest: Value = serde_json::from_str(include_str!("../plugin.json")).unwrap();
    let mut defaults = json!({"automatic":true,"alice":"Зелёный","oleg":"Синий"});
    for key in ["builtin", "custom"] {
        let field = manifest["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["key"] == key)
            .unwrap();
        defaults[key] = field["default"].clone();
    }
    let mut a = new(false);
    a.configure(&defaults, 0);
    listen(&mut a, "a", "алиса", 10);
    assert_eq!(sample(&a.display.bus.bytes), [0, 16, 0, 0]);
    listen(&mut a, "b", "слово", 20);
    assert_eq!(sample(&a.display.bus.bytes), [0, 0, 16, 0]);
    defaults["custom"] = json!("Янтарный");
    a.configure(&defaults, 30);
    listen(&mut a, "b", "слово", 40);
    assert_eq!(sample(&a.display.bus.bytes), [16, 4, 0, 0]);
}

#[test]
fn profiles_are_distinct_even_with_same_wake_source_and_persist_across_restart() {
    let mut a = new(true);
    let p1 = "profile-in-test-one";
    let p2 = "profile-in-test-two";
    let c1 = code_for(p1);
    let c2 = code_for(p2);
    for id in [p1, p2] {
        listen(&mut a, id, "слово", 50);
        event(&mut a, "dialog.ended", id, 60);
        let message = a.action("profile-code", 80, 12).unwrap();
        assert!(message.starts_with(&code_for(id)));
        assert!(!message.contains(id));
        assert_eq!(a.display.bus.bytes, DARK);
    }
    let cfg = json!({"automatic":true,"profiles":[
        {"code":c1.to_lowercase().replace('-', " "), "tone":"Янтарный"},
        {"code":c2, "tone":"Зелёный"}
    ]});
    for mut app in [a, new(false)] {
        app.configure(&cfg, 90);
        listen(&mut app, p1, "слово", 100);
        assert_eq!(sample(&app.display.bus.bytes), [16, 4, 0, 0]);
        listen(&mut app, p2, "слово", 110);
        assert_eq!(sample(&app.display.bus.bytes), [0, 16, 0, 0]);
        event(&mut app, "dialog.ended", p1, 120);
        assert!(app
            .action("profile-code", 130, 12)
            .unwrap()
            .starts_with(&c2));
        event(&mut app, "dialog.speaking_start", "", 500);
        assert_eq!(sample(&app.display.bus.bytes), [0, 16, 0, 0]);
        listen(&mut app, p1, "алиса", 800);
        assert_eq!(sample(&app.display.bus.bytes), [16, 4, 0, 0]);
        app.configure(&json!({"automatic":true,"profiles":[]}), 850);
        listen(&mut app, p1, "слово", 900);
        assert_eq!(sample(&app.display.bus.bytes), [0, 8, 16, 0]);
    }
}

#[test]
fn profile_codes_are_labels_for_usable_ids_only() {
    assert_eq!(code_for("hello"), "4F9F-2CAB");
    assert_eq!(light::profile_code("  "), None);
    assert_eq!(light::profile_code(&"x".repeat(257)), None);
    let mut a = new(false);
    listen(&mut a, "x", "слово", 10);
    assert!(!a
        .action("profile-code", 11, 12)
        .unwrap()
        .contains(&code_for("x")));
    a.configure(&json!({"automatic":true}), 12);
    listen(&mut a, "x", "слово", 40);
    event(&mut a, "dialog.ended", "x", 50);
    listen(&mut a, "", "кнопка в настройках", 60);
    assert!(!a
        .action("profile-code", 70, 12)
        .unwrap()
        .contains(&code_for("x")));
    assert_eq!(sample(&a.display.bus.bytes), [0, 0, 0, 16]);
}

#[test]
fn invalid_rule_and_duplicate_do_not_break_lighting() {
    let mut a = new(true);
    let code = code_for("speaker");
    a.configure(
        &json!({"automatic":true,"profiles":[
            {"code":"-," ,"tone":"Зелёный"},
            {"code":"+abcdef0","tone":"Зелёный"},
            {"code":code,"tone":"Синий"},
            {"code":code,"tone":"Зелёный"},
            {"code":code_for("new"),"tone":"bad"}
        ]}),
        0,
    );
    listen(&mut a, "speaker", "яндекс", 10);
    assert_eq!(sample(&a.display.bus.bytes), [0, 0, 16, 0]);
    let status = a.action("status", 20, 12).unwrap();
    assert!(status.contains("— 4."));
    assert!(!status.contains(&code));
    listen(&mut a, "new", "яндекс", 30);
    assert_eq!(sample(&a.display.bus.bytes), [9, 0, 16, 0]);
}

#[test]
fn all_profile_rows_work_and_manual_tests_still_use_group_color() {
    let mut a = new(true);
    let rows: Vec<_> = (0..16)
        .map(|k| json!({"code":code_for(&k.to_string()),"tone":"Зелёный"}))
        .collect();
    a.configure(&json!({"automatic":true,"profiles":rows}), 0);
    for i in 0..16 {
        let id = i.to_string();
        listen(&mut a, &id, "слово", i * 100);
        assert_eq!(sample(&a.display.bus.bytes), [0, 16, 0, 0]);
        event(&mut a, "dialog.ended", &id, i * 100 + 10);
    }
    a.action("custom-test", 2000, 12).unwrap();
    assert_eq!(sample(&a.display.bus.bytes), [0, 8, 16, 0]);
}

#[test]
fn separate_words_for_one_profile_use_the_same_override() {
    let mut a = new(true);
    a.configure(
        &json!({"automatic":true,"profiles":[{"code":code_for("one"),"tone":"Янтарный"}]}),
        0,
    );
    for (i, s) in ["слово", "яндекс", "кнопка в настройках", "алиса"]
        .iter()
        .enumerate()
    {
        listen(&mut a, "one", s, 10 * i as u64);
        assert_eq!(sample(&a.display.bus.bytes), [16, 4, 0, 0]);
    }
    a.event(
        &json!({"type":"dialog.ended","profile":"one","reason":"error"}),
        50,
        12,
    );
    assert_eq!(sample(&a.display.bus.bytes), [16, 0, 0, 0]);
}
