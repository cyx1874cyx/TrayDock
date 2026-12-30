pub struct IconPreset {
    pub id: &'static str,
    pub default_color: &'static str,
    pub keywords: &'static [&'static str],
    pub svg_body: &'static str,
}

pub const PRESETS: &[IconPreset] = &[
    IconPreset {
        id: "wrench",
        default_color: "#38bdf8",
        keywords: &["工具", "tool", "util", "维修", "维护"],
        svg_body: r##"<path d="M21 9a7 7 0 0 1-9 6L6 21a3 3 0 0 1-4-4l6-6a7 7 0 0 1 9-9l-5 5 1 3 3 1 5-5Z"/><path fill="#fff" opacity=".45" d="M8 11a7 7 0 0 1 9-9l-5 5 1 3 3 1 5-5a7 7 0 0 1-9 9Z"/><circle cx="4.5" cy="18.5" r="1.3" fill="#173256"/>"##,
    },
    IconPreset {
        id: "bot",
        default_color: "#a78bfa",
        keywords: &["agent", "ai", "智能", "机器", "bot", "llm", "模型", "gpt"],
        svg_body: r##"<path stroke="{C}" stroke-width="2" d="M12 7V3M2 12v3m20-3v3"/><circle cx="12" cy="3" r="2"/><rect x="3" y="6" width="18" height="15" rx="5"/><rect x="5" y="9" width="14" height="8" rx="4" fill="#252046"/><path stroke="#a6faff" stroke-width="2.5" d="M9 12v2m6-2v2"/>"##,
    },
    IconPreset {
        id: "briefcase",
        default_color: "#60a5fa",
        keywords: &["办公", "office", "工作", "work", "商务"],
        svg_body: r##"<rect x="8" y="3" width="8" height="6" rx="2" fill="none" stroke="{C}" stroke-width="2"/><rect x="1" y="6" width="22" height="15" rx="3"/><path fill="#082979" opacity=".38" d="M1 11q11 5 22 0v7q0 3-3 3H4q-3 0-3-3Z"/><rect x="10" y="12" width="4" height="4" rx="1" fill="white"/>"##,
    },
    IconPreset {
        id: "cog",
        default_color: "#fb923c",
        keywords: &["机械", "仿真", "cad", "cae", "3d", "结构", "工程", "solid", "ansys", "matlab"],
        svg_body: r##"<path fill-rule="evenodd" d="M10 1h4l1 3 2 1 3-.5 2 4-2 2v3l2 2-2 4-3-.5-2 1-1 3h-4l-1-3-2-1-3 .5-2-4 2-2v-3l-2-2 2-4 3 .5 2-1ZM8 12a4 4 0 1 0 8 0 4 4 0 1 0-8 0"/><circle cx="12" cy="12" r="5" stroke="white" opacity=".5" stroke-width="2" fill="none"/>"##,
    },
    IconPreset {
        id: "palette",
        default_color: "#f472b6",
        keywords: &["平面", "设计", "美工", "ps", "ui", "design", "画", "图"],
        svg_body: r##"<path d="M12 1a11 11 0 0 0 0 22c6 0-1-7 5-7C27 16 22 1 12 1"/><circle cx="6" cy="15" r="2" fill="#663ab6"/><circle cx="6.5" cy="9" r="2" fill="#235dda"/><circle cx="12" cy="6" r="2" fill="#fff"/><circle cx="17.5" cy="9" r="2" fill="#ffe76b"/>"##,
    },
    IconPreset {
        id: "cpu",
        default_color: "#34d399",
        keywords: &["嵌入", "芯片", "硬件", "单片机", "stm", "fpga", "pcb", "电路", "mcu", "embed"],
        svg_body: r##"<path stroke="{C}" stroke-width="2" d="M7 2v20m5 0V2m5 0v20M2 7h20m0 5H2m0 5h20"/><rect x="4" y="4" width="16" height="16" rx="3"/><rect x="7" y="7" width="10" height="10" rx="2" fill="#074542"/><rect x="9" y="9" width="6" height="6" rx="1"/>"##,
    },
    IconPreset {
        id: "rocket",
        default_color: "#fb7185",
        keywords: &["项目", "project", "工程项目", "启动"],
        svg_body: r##"<path fill="#ffb53d" d="M9 17Q8 22 1 23Q2 16 7 15Z"/><path d="M4 13 2 12Q4 6 12 7l5 5q1 8-5 10l-1-3Z"/><path fill="#fff" d="M5 13Q12 1 22 2q1 10-11 17Z"/><path d="M14 4q4-2.5 8-2 0 5-2 8Z"/><circle cx="14" cy="10" r="2.7" fill="#4378dc"/><path fill="#b4c7ef" d="M8 16q8-2 12-6-2 5-9 9Z"/>"##,
    },
    IconPreset {
        id: "grid",
        default_color: "#22d3ee",
        keywords: &["软件", "app", "应用", "程序", "套件"],
        svg_body: r##"<rect x="2" y="2" width="9" height="9" rx="2.5"/><rect x="13" y="2" width="9" height="9" rx="2.5" fill="#afacff" transform="rotate(15 17.5 6.5)"/><rect x="2" y="13" width="9" height="9" rx="2.5" fill="#5188ee"/><rect x="13" y="13" width="9" height="9" rx="2.5"/>"##,
    },
    IconPreset {
        id: "terminal",
        default_color: "#4ade80",
        keywords: &["代码", "开发", "dev", "code", "编程", "ide", "终端"],
        svg_body: r##"<rect x="1" y="3" width="22" height="18" rx="3"/><rect x="2" y="6" width="20" height="14" rx="2" fill="#192a3d"/><path d="m6 10 3 3-3 3m6 0h5" stroke="{C}" stroke-width="2" fill="none"/>"##,
    },
    IconPreset {
        id: "book",
        default_color: "#fbbf24",
        keywords: &["文档", "学习", "资料", "笔记", "书", "doc", "note", "论文"],
        svg_body: r##"<rect x="4" y="2" width="16" height="20" rx="3"/><path d="M8 2h1v15H8" fill="#9c5100"/><path d="M20 17H8a2 2 0 0 0 0 4h12" fill="#fff"/><path stroke="white" stroke-width="2" d="M12 7h5"/>"##,
    },
    IconPreset {
        id: "globe",
        default_color: "#38bdf8",
        keywords: &["网络", "浏览器", "web", "net", "代理", "网站", "云"],
        svg_body: r##"<circle cx="12" cy="12" r="11"/><path d="M2 12h20M12 2c-6 5-6 15 0 20 6-5 6-15 0-20Z" stroke="white" opacity=".85" stroke-width="1.5" fill="none"/>"##,
    },
    IconPreset {
        id: "shield",
        default_color: "#34d399",
        keywords: &["安全", "系统", "杀毒", "防护", "system", "security"],
        svg_body: r##"<path d="m12 1 10 4q0 14-10 18Q2 19 2 5Z"/><path d="M12 1v22Q2 19 2 5Z" fill="white" opacity=".28"/><path d="m7 12 3 3 7-7" stroke="#fff" stroke-width="2.2" fill="none"/>"##,
    },
    IconPreset {
        id: "film",
        default_color: "#f43f5e",
        keywords: &["视频", "影音", "剪辑", "影视", "video", "media"],
        svg_body: r##"<rect x="1" y="4" width="22" height="16" rx="4"/><path d="m10 8 7 4-7 4Z" fill="white"/>"##,
    },
    IconPreset {
        id: "music",
        default_color: "#e879f9",
        keywords: &["音乐", "音频", "music", "audio", "声"],
        svg_body: r##"<path d="M7 15V5l14-3v14a4 3.5 0 1 1-3-3V8l-8 2v8a4 3.5 0 1 1-3-3Z"/>"##,
    },
    IconPreset {
        id: "gamepad",
        default_color: "#818cf8",
        keywords: &["游戏", "娱乐", "game", "steam"],
        svg_body: r##"<path d="M5 6q7-2 14 0c3 1 6 15 1 14l-5-4H9l-5 4C-1 21 2 7 5 6"/><path d="M5 11h5m-2.5-2.5v5" stroke="white" stroke-width="2"/><circle cx="15" cy="12" r="1.5" fill="#242864"/><circle cx="18" cy="9" r="1.5" fill="white"/>"##,
    },
    IconPreset {
        id: "image",
        default_color: "#2dd4bf",
        keywords: &["图片", "素材", "相册", "photo", "image", "壁纸"],
        svg_body: r##"<rect x="1" y="3" width="22" height="18" rx="3"/><circle cx="7" cy="9" r="2.5" fill="#fff6ae"/><path d="m2 18 6-5 3 2 6-6 6 6v3q0 3-3 3H4Z" fill="#163a83" opacity=".62"/>"##,
    },
    IconPreset {
        id: "database",
        default_color: "#60a5fa",
        keywords: &["数据", "存储", "db", "sql", "备份", "盘"],
        svg_body: r##"<path d="M3 5h18v14a9 3.5 0 0 1-18 0Z"/><ellipse cx="12" cy="5" rx="9" ry="3.5" fill="white" opacity=".65"/><path stroke="white" opacity=".6" stroke-width="1.5" fill="none" d="M3 10a9 3.5 0 0 0 18 0M3 15a9 3.5 0 0 0 18 0"/>"##,
    },
    IconPreset {
        id: "cloud",
        default_color: "#38bdf8",
        keywords: &["网盘", "同步", "cloud", "drive"],
        svg_body: r##"<path d="M6 20a5 5 0 0 1-1-10 7 7 0 0 1 14 0 5 5 0 0 1-1 10Z"/><path d="M1 15q1-10 15 0-14-4-11 5-4-1-4-5" fill="#fff" opacity=".35"/>"##,
    },
    IconPreset {
        id: "box",
        default_color: "#f59e0b",
        keywords: &["箱", "杂项", "临时", "下载", "download", "包"],
        svg_body: r##"<path d="m12 1 10 5v12l-10 5-10-5V6Z"/><path d="m12 11 10-5v12l-10 5Z" fill="#643400" opacity=".38"/><path d="m2 6 10-5 10 5-10 5Z" fill="#fff" opacity=".35"/><path d="m7 4 10 5v4" fill="none" stroke="#fff" stroke-width="2"/>"##,
    },
    IconPreset {
        id: "message",
        default_color: "#34d399",
        keywords: &["聊天", "社交", "通讯", "chat", "微信", "qq", "mail", "邮件"],
        svg_body: r##"<path d="M12 2C0 2-1 13 4 18l-1 5 6-2C25 24 29 2 12 2"/><path stroke="white" stroke-width="2" d="M7 10h10M7 14h6"/>"##,
    },
    IconPreset {
        id: "zap",
        default_color: "#facc15",
        keywords: &["常用", "快捷", "quick", "高频", "热"],
        svg_body: r##"<path d="M14 1 2 14h8l-1 9L22 9h-9Z"/>"##,
    },
    IconPreset {
        id: "star",
        default_color: "#fbbf24",
        keywords: &["收藏", "精选", "fav", "star"],
        svg_body: r##"<path d="m12 1 3.5 7L23 9l-5.5 5.5L19 22l-7-3.5L5 22l1.5-7.5L1 9l7.5-1Z"/>"##,
    },
    IconPreset {
        id: "folder",
        default_color: "#eab308",
        keywords: &[],
        svg_body: r##"<path d="M1 6q0-3 3-3h5l3 3h8q3 0 3 3v9q0 3-3 3H4q-3 0-3-3Z"/><rect x="3" y="8" width="18" height="10" rx="2" fill="white"/><rect x="1" y="10" width="22" height="11" rx="2"/>"##,
    },
];

pub fn get_preset_by_id(id: &str) -> Option<&'static IconPreset> {
    PRESETS.iter().find(|p| p.id == id)
}

pub fn guess_preset_for_name(name: &str) -> &'static IconPreset {
    let lower = name.to_lowercase();
    if lower.is_empty() {
        return get_preset_by_id("folder").unwrap();
    }
    if lower.contains("办公") {
        return get_preset_by_id("briefcase").unwrap();
    }
    if lower.contains("软件") || lower.contains("应用") {
        return get_preset_by_id("grid").unwrap();
    }
    for preset in PRESETS {
        if preset.keywords.iter().any(|kw| lower.contains(kw)) {
            return preset;
        }
    }
    get_preset_by_id("folder").unwrap()
}

pub fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
        let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
        return Some((r, g, b));
    }
    if clean.len() == 3 {
        let r = u8::from_str_radix(&clean[0..1], 16).ok()? * 17;
        let g = u8::from_str_radix(&clean[1..2], 16).ok()? * 17;
        let b = u8::from_str_radix(&clean[2..3], 16).ok()? * 17;
        return Some((r, g, b));
    }
    None
}

fn mix_rgb(a: (u8, u8, u8), b: (u8, u8, u8), a_weight: f32) -> (u8, u8, u8) {
    let bw = 1.0 - a_weight;
    (
        (a.0 as f32 * a_weight + b.0 as f32 * bw).round().clamp(0.0, 255.0) as u8,
        (a.1 as f32 * a_weight + b.1 as f32 * bw).round().clamp(0.0, 255.0) as u8,
        (a.2 as f32 * a_weight + b.2 as f32 * bw).round().clamp(0.0, 255.0) as u8,
    )
}

fn rgb_hex(c: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

pub fn build_preset_svg(preset_id: Option<&str>, color_override: Option<&str>, fallback_name: &str) -> String {
    let preset = preset_id
        .and_then(get_preset_by_id)
        .unwrap_or_else(|| guess_preset_for_name(fallback_name));
    let base_rgb = color_override
        .and_then(parse_hex_rgb)
        .or_else(|| parse_hex_rgb(preset.default_color))
        .unwrap_or((56, 189, 248));
    let c_hex = rgb_hex(base_rgb);
    let top_hex = rgb_hex(mix_rgb(base_rgb, (255, 255, 255), 0.55));
    let bot_hex = rgb_hex(mix_rgb(base_rgb, (0x16, 0x10, 0x44), 0.70));
    let body = preset.svg_body.replace("{C}", &c_hex);

    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="url(#g)" stroke-linecap="round" stroke-linejoin="round">
<defs><linearGradient id="g" x1="0%" y1="0%" x2="35%" y2="100%">
<stop offset="0%" stop-color="{top_hex}"/>
<stop offset="52%" stop-color="{c_hex}"/>
<stop offset="100%" stop-color="{bot_hex}"/>
</linearGradient></defs>
{body}
</svg>"##
    )
}

pub fn render_svg_to_bgra(svg: &str, size_px: u32) -> Option<Vec<u8>> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(svg, &opt).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size_px, size_px)?;
    let sx = size_px as f32 / tree.size().width();
    let sy = size_px as f32 / tree.size().height();
    let scale = sx.min(sy);
    let tx = (size_px as f32 - tree.size().width() * scale) * 0.5;
    let ty = (size_px as f32 - tree.size().height() * scale) * 0.5;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny-skia Pixmap is premultiplied RGBA; convert to premultiplied BGRA for Direct2D/DIB
    let src = pixmap.data();
    let mut bgra = vec![0u8; src.len()];
    for (s, d) in src.chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
    Some(bgra)
}

pub fn fallback_entry_svg(is_dir: bool) -> &'static str {
    if is_dir {
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none">
<path d="M2.5 6.2A2.2 2.2 0 0 1 4.7 4h4.1a2 2 0 0 1 1.56.75l1.04 1.25a1 1 0 0 0 .78.37H19.3A2.2 2.2 0 0 1 21.5 8.57V17.8A2.2 2.2 0 0 1 19.3 20H4.7a2.2 2.2 0 0 1-2.2-2.2V6.2Z" fill="#fbbf24" fill-opacity="0.92"/>
<path d="M2.5 9c0-.66.54-1.2 1.2-1.2h16.6c.66 0 1.2.54 1.2 1.2v8.8A2.2 2.2 0 0 1 19.3 20H4.7a2.2 2.2 0 0 1-2.2-2.2V9Z" fill="#eab308"/>
<path d="M3.7 7.8h16.6c.66 0 1.2.54 1.2 1.2v.65h-19V9c0-.66.54-1.2 1.2-1.2Z" fill="#ffffff" fill-opacity="0.24"/>
</svg>"##
    } else {
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#94a3b8" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">
<path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/>
<polyline points="14 2 14 8 20 8"/>
</svg>"##
    }
}
