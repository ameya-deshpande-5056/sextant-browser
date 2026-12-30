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
    let mut target: Option<String> = None;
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
        } else if target.is_none() {
            target = Some(arg);
        } else {
            eprintln!("unexpected argument: {arg}");
            std::process::exit(2);
        }
    }

    let (title, html, base_dir, source_path) = match target {
        Some(arg) if arg.starts_with("https://") => {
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
                    (
                        format!("Sextant [EXPERIMENTAL] — {}", preview.final_url),
                        preview.inlined_html,
                        None,
                        None,
                    )
                }
                Err(err) => {
                    eprintln!("[experimental] fetch failed for {arg}: {err}");
                    std::process::exit(1);
                }
            }
        }
        Some(path) => match fs::read_to_string(&path) {
            Ok(content) => {
                let p = std::path::PathBuf::from(&path);
                let parent = p.parent().map(std::path::Path::to_path_buf);
                (format!("Sextant — {path}"), content, parent, Some(p))
            }
            Err(err) => {
                eprintln!("failed to read {path}: {err}");
                std::process::exit(1);
            }
        },
        None => (
            "Sextant Browser — M2".to_owned(),
            DEFAULT_HTML.to_owned(),
            None,
            None,
        ),
    };

    if let Err(err) =
        sextant_render::run_window_with_source(title, html, base_dir, source_path, theme)
    {
        eprintln!("window error: {err}");
        std::process::exit(1);
    }
}
