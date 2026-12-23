//! Generate the README diagram from sampled frames, with no device access.
#![allow(dead_code)]
#[path = "../src/light.rs"]
mod light;
#[path = "../src/panel.rs"]
mod panel;
use light::{Group, Phase, Renderer, Settings, Show};

fn main() {
    let renderer = Renderer::new();
    let cfg = Settings::from(&serde_json::Value::Null);
    println!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="322" viewBox="0 0 1080 322" role="img" aria-labelledby="title desc">
<title id="title">Три состояния диалога</title>
<desc id="desc">Слева вся панель мягко загорается. В центре виден сектор ожидания. Справа волна расходится от логотипа. Схема по трём кадрам плагина.</desc>
<defs>
<linearGradient id="bg" x2="1" y2="0.9"><stop stop-color="#161931"/><stop offset="1" stop-color="#0b101e"/></linearGradient>
<linearGradient id="rim" x2="0.25" y2="1"><stop stop-color="#475575"/><stop offset="1" stop-color="#222b43"/></linearGradient>
<radialGradient id="glow"><stop stop-color="#50c5ff" stop-opacity=".85"/><stop offset=".42" stop-color="#0087ff" stop-opacity=".47"/><stop offset="1" stop-color="#0055ff" stop-opacity="0"/></radialGradient>
<g id="led"><circle r="16" fill="url(#glow)"/><circle r="2.85" fill="#9eddff"/></g>
<g id="board"><rect x="-96" y="-89" width="192" height="185" rx="33" fill="#060911" stroke="#262e47"/><rect x="-96" y="-92" width="192" height="184" rx="33" fill="#0c1428" stroke="url(#rim)" stroke-width="2"/></g>
</defs>
<rect width="1080" height="322" rx="22" fill="url(#bg)"/>
<path d="M360 46V277M720 46V277" stroke="#34384e"/>
<g font-family="DejaVu Sans, sans-serif" text-anchor="middle">"##
    );
    let phases = [
        (Phase::Hear, 350, "Слушает", "Плавное включение"),
        (Phase::Wait, 800, "Думает", "Вращение по кругу"),
        (Phase::Talk, 110, "Отвечает", "Волна от центра"),
    ];
    for (n, (phase, ms, label, caption)) in phases.into_iter().enumerate() {
        let frame = renderer.frame(&cfg, Show::Dialog(Group::Custom, phase), ms, 12);
        println!(
            r##"<g transform="translate({} 121)"><use href="#board"/>"##,
            180 + 360 * n
        );
        for i in 0..88 {
            let (x, y) = light::xy(i);
            let intensity = f32::from(frame[i * 4 + 2]) / 16.0;
            let unit = if i >= 84 { 7 } else { 11 };
            println!(
                r##"<use href="#led" x="{}" y="{}" opacity="{:.3}"/>"##,
                x * unit,
                y * unit,
                intensity
            );
        }
        println!(
            r##"<text y="139" font-size="26" font-weight="bold" fill="#f3f5ff">{label}</text>
<text y="169" font-size="17" fill="#abbad2">{caption}</text></g>"##
        );
    }
    println!("</g></svg>");
}
