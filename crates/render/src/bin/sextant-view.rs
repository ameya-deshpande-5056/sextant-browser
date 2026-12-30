//! `sextant-view` — M2 local HTML/CSS viewer using `winit`, Stylo, Parley, Taffy, and Vello.

use std::env;
use std::fs;

const DEFAULT_HTML: &str = r#"<!doctype html>
<html>
<head>
  <title>Sextant Browser (M2)</title>
  <style>
    body { background-color: #f8fafc; padding: 24px; color: #0f172a; }
    .card { background-color: #ffffff; border: 2px solid #cbd5e1; padding: 20px; margin: 12px 0px; }
    .row { display: flex; flex-direction: row; gap: 16px; margin: 16px 0px; }
    .pill { background-color: #1d4ed8; color: #ffffff; padding: 10px 16px; }
    .pill.green { background-color: #047857; }
    .pill.amber { background-color: #b45309; }
    h1 { color: #1e3a8a; }
    #note { color: #475569; font-size: 14px; }
  </style>
</head>
<body>
  <div class="card">
    <h1>Sextant M2 Rendering Window</h1>
    <p>Rendered with html5ever, Stylo CSS, Parley text shaping, Taffy layout, and Vello CPU rasterization inside a winit window.</p>
    <div class="row">
      <div class="pill">Stylo 0.26</div>
      <div class="pill green">Parley 0.7</div>
      <div class="pill amber">Vello CPU 0.5</div>
    </div>
    <p id="note">Press Escape or close the window to exit.</p>
  </div>
</body>
</html>
"#;

fn main() {
    let mut theme = sextant_render::ThemeKind::Light;
    let mut targets: Vec<String> = Vec::new();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--theme" {
            match args.next().as_deref() {
                Some("light") => theme = sextant_render::ThemeKind::Light,
                Some("dark") => theme = sextant_render::ThemeKind::Dark,
                Some("high-contrast" | "hc") => theme = sextant_render::ThemeKind::HighContrast,
                other => {
                    eprintln!("unknown --theme value: {other:?} (use light|dark|high-contrast)");
                    std::process::exit(2);
                }
            }
        } else {
            targets.push(arg);
        }
    }

    let mut tabs: Vec<sextant_render::WindowTab> = Vec::new();
    if targets.is_empty() {
        tabs.push(sextant_render::WindowTab {
            title: "Sextant Browser — M2".to_owned(),
            address_text: "about:sextant".to_owned(),
            html: DEFAULT_HTML.to_owned(),
            base_dir: None,
            source_path: None,
        });
    } else {
        for arg in targets {
            if arg.starts_with("https://") {
                eprintln!(
                    "[experimental] fetching {arg} (TLS verified, no JS, no cookies, no forms)..."
                );
                let limits = sextant_render::PreviewLimits::default();
                match sextant_render::fetch_https_preview(&arg, &limits) {
                    Ok(preview) => {
                        eprintln!(
                            "[experimental] fetched {} ({} bytes HTML, {} stylesheets)",
                            preview.final_url,
                            preview.html.len(),
                            preview.stylesheet_count
                        );
                        tabs.push(sextant_render::WindowTab {
                            title: format!("Sextant [EXPERIMENTAL] — {}", preview.final_url),
                            address_text: preview.final_url,
                            html: preview.inlined_html,
                            base_dir: None,
                            source_path: None,
                        });
                    }
                    Err(err) => {
                        eprintln!("[experimental] fetch failed for {arg}: {err}");
                        std::process::exit(1);
                    }
                }
            } else {
                match fs::read_to_string(&arg) {
                    Ok(content) => {
                        let p = std::path::PathBuf::from(&arg);
                        let parent = p.parent().map(std::path::Path::to_path_buf);
                        let label = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&arg)
                            .to_owned();
                        tabs.push(sextant_render::WindowTab {
                            title: label,
                            address_text: arg,
                            html: content,
                            base_dir: parent,
                            source_path: Some(p),
                        });
                    }
                    Err(err) => {
                        eprintln!("failed to read {arg}: {err}");
                        std::process::exit(1);
                    }
                }
            }
        }
    }

    if let Err(err) = sextant_render::run_window_with_tabs(tabs, theme) {
        eprintln!("window error: {err}");
        std::process::exit(1);
    }
}
