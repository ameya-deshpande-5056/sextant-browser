//! Desktop window powered by **`winit 0.30.13`** and **`softbuffer 0.4.8`**.
//!
//! Renders local HTML and CSS through Stylo → Parley → Taffy → Vello (`vello_cpu`) and presents
//! the resulting framebuffer in a native window.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;

use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use crate::chrome::{
    ChromeHitTarget, ChromeInteractionState, ChromeTabItem, hit_test_chrome, layout_chrome,
};
use crate::render_browser_frame_multi_tab_to_pixmap;
use crate::text::TextEngine;
use crate::ui_tokens::ThemeKind;

/// State for a single tab inside the desktop `sextant-view` window.
#[derive(Debug, Clone)]
pub struct WindowTab {
    /// Tab title shown in the tab strip.
    pub title: String,
    /// Text shown in the address bar while this tab is active.
    pub address_text: String,
    /// HTML document source for this tab.
    pub html: String,
    /// Optional local directory allowed for relative `<img>` loads.
    pub base_dir: Option<PathBuf>,
    /// Optional local file path re-read on `Reload` / `F5`.
    pub source_path: Option<PathBuf>,
}

struct BrowserWindowApp {
    tabs: Vec<WindowTab>,
    active_tab: usize,
    modifiers: ModifiersState,
    theme: ThemeKind,
    chrome_state: ChromeInteractionState,
    text_engine: TextEngine,
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
}

impl BrowserWindowApp {
    fn open_local_path(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        let path = PathBuf::from(trimmed);
        if let Ok(content) = std::fs::read_to_string(&path)
            && let Some(tab) = self.tabs.get_mut(self.active_tab)
        {
            tab.base_dir = path.parent().map(std::path::Path::to_path_buf);
            tab.title = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(trimmed)
                .to_owned();
            tab.address_text = trimmed.to_owned();
            tab.source_path = Some(path);
            tab.html = content;
            self.chrome_state.address_focused = false;
            self.redraw();
        }
    }

    fn close_tab(&mut self, idx: usize, event_loop: &ActiveEventLoop) {
        if self.tabs.len() <= 1 {
            event_loop.exit();
            return;
        }
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab > idx || self.active_tab >= self.tabs.len() {
            self.active_tab = self.active_tab.saturating_sub(1);
        }
        self.chrome_state.address_focused = false;
        if let Some(window) = self.window.as_ref() {
            window.set_title(&self.tabs[self.active_tab].title);
        }
        self.redraw();
    }

    fn close_active_tab(&mut self, event_loop: &ActiveEventLoop) {
        self.close_tab(self.active_tab, event_loop);
    }

    fn new_tab(&mut self) {
        self.tabs.push(WindowTab {
            title: "New Tab".to_owned(),
            address_text: String::new(),
            html: "<!doctype html><html><body style=\"font-family:sans-serif;padding:24px;color:#334155\"><h2>New Tab</h2><p>Type a local HTML file path in the address bar and press Enter.</p></body></html>".to_owned(),
            base_dir: None,
            source_path: None,
        });
        self.active_tab = self.tabs.len() - 1;
        self.chrome_state.address_focused = true;
        if let Some(window) = self.window.as_ref() {
            window.set_title("New Tab");
        }
        self.redraw();
    }

    fn reload_local(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab)
            && let Some(path) = tab.source_path.as_ref()
            && let Ok(content) = std::fs::read_to_string(path)
        {
            tab.html = content;
        }
        self.redraw();
    }

    fn redraw(&mut self) {
        let (Some(window), Some(surface)) = (self.window.as_ref(), self.surface.as_mut()) else {
            return;
        };
        let Some(active) = self.tabs.get(self.active_tab) else {
            return;
        };
        let size = window.inner_size();
        const MAX_FRAMEBUFFER_DIM: u32 = 4096;
        let clamped_w = size.width.min(MAX_FRAMEBUFFER_DIM);
        let clamped_h = size.height.min(MAX_FRAMEBUFFER_DIM);
        let (Some(nw), Some(nh)) = (NonZeroU32::new(clamped_w), NonZeroU32::new(clamped_h)) else {
            return;
        };
        let width_u16 = u16::try_from(clamped_w).unwrap_or(4096);
        let height_u16 = u16::try_from(clamped_h).unwrap_or(4096);
        if surface.resize(nw, nh).is_err() {
            return;
        }
        let chrome_tabs: Vec<ChromeTabItem> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| ChromeTabItem {
                title: t.title.clone(),
                active: i == self.active_tab,
                unloaded: false,
            })
            .collect();
        let pixmap = render_browser_frame_multi_tab_to_pixmap(
            &chrome_tabs,
            &active.address_text,
            &active.html,
            width_u16,
            height_u16,
            &mut self.text_engine,
            active.base_dir.as_deref(),
            self.theme,
            &self.chrome_state,
        );
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        // `softbuffer` expects packed `0x00RRGGBB` u32 pixels.
        for (dst, px) in buffer.iter_mut().zip(pixmap.data().iter()) {
            *dst = (u32::from(px.r) << 16) | (u32::from(px.g) << 8) | u32::from(px.b);
        }
        let _ = buffer.present();
    }
}

impl ApplicationHandler for BrowserWindowApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let title = self
            .tabs
            .get(self.active_tab)
            .map(|t| t.title.clone())
            .unwrap_or_else(|| "Sextant Browser".to_owned());
        let attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(960.0, 640.0));
        let Ok(window) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let window = Rc::new(window);
        let Ok(context) = Context::new(window.clone()) else {
            event_loop.exit();
            return;
        };
        let Ok(surface) = Surface::new(&context, window.clone()) else {
            event_loop.exit();
            return;
        };
        self.window = Some(window);
        self.surface = Some(surface);
        self.redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(new_mods) => {
                self.modifiers = new_mods.state();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Character(ref ch),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self.modifiers.control_key() => match ch.to_ascii_lowercase().as_str() {
                "t" => self.new_tab(),
                "w" => self.close_active_tab(event_loop),
                "l" => {
                    if !self.chrome_state.address_focused {
                        self.chrome_state.address_focused = true;
                        self.redraw();
                    }
                }
                "r" => self.reload_local(),
                _ => {}
            },
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Escape),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                if self.chrome_state.address_focused {
                    self.chrome_state.address_focused = false;
                    self.redraw();
                } else {
                    event_loop.exit();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Backspace),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } if self.chrome_state.address_focused => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab)
                    && tab.address_text.pop().is_some()
                {
                    self.redraw();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Enter),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self.chrome_state.address_focused => {
                if let Some(target) = self
                    .tabs
                    .get(self.active_tab)
                    .map(|t| t.address_text.clone())
                {
                    self.open_local_path(&target);
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        text: Some(text),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } if self.chrome_state.address_focused => {
                let mut changed = false;
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    for ch in text.chars() {
                        if !ch.is_control() {
                            tab.address_text.push(ch);
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.redraw();
                }
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::Tab),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } if self.tabs.len() > 1 && !self.chrome_state.address_focused => {
                self.active_tab = (self.active_tab + 1) % self.tabs.len();
                self.redraw();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F5),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                self.reload_local();
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        logical_key: Key::Named(NamedKey::F2),
                        state: ElementState::Pressed,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                self.theme = match self.theme {
                    ThemeKind::Light => ThemeKind::Dark,
                    ThemeKind::Dark => ThemeKind::HighContrast,
                    ThemeKind::HighContrast => ThemeKind::Light,
                };
                self.redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some(window) = self.window.as_ref() else {
                    return;
                };
                const MAX_FRAMEBUFFER_DIM: u32 = 4096;
                let size = window.inner_size();
                let clamped_w = size.width.min(MAX_FRAMEBUFFER_DIM);
                let clamped_h = size.height.min(MAX_FRAMEBUFFER_DIM);
                let layout = layout_chrome(clamped_w as f32, clamped_h as f32, self.tabs.len());
                let hit = hit_test_chrome(&layout, position.x as f32, position.y as f32);
                if hit != self.chrome_state.hovered {
                    self.chrome_state.hovered = hit;
                    self.redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if self.chrome_state.hovered.take().is_some()
                    || self.chrome_state.pressed.take().is_some()
                {
                    self.redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let hit = self.chrome_state.hovered;
                let next_focus = hit == Some(ChromeHitTarget::AddressBar);
                if self.chrome_state.pressed != hit
                    || self.chrome_state.address_focused != next_focus
                {
                    self.chrome_state.pressed = hit;
                    self.chrome_state.address_focused = next_focus;
                    self.redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                let prev = self.chrome_state.pressed.take();
                let hovered = self.chrome_state.hovered;
                if prev == Some(ChromeHitTarget::Reload) && hovered == Some(ChromeHitTarget::Reload)
                {
                    self.reload_local();
                } else if prev == Some(ChromeHitTarget::NewTab)
                    && hovered == Some(ChromeHitTarget::NewTab)
                {
                    self.new_tab();
                } else if let Some(ChromeHitTarget::CloseTab(idx)) = prev
                    && hovered == Some(ChromeHitTarget::CloseTab(idx))
                    && idx < self.tabs.len()
                {
                    self.close_tab(idx, event_loop);
                } else if let Some(ChromeHitTarget::Tab(idx)) = prev
                    && hovered == Some(ChromeHitTarget::Tab(idx))
                    && idx < self.tabs.len()
                    && idx != self.active_tab
                {
                    self.active_tab = idx;
                    self.chrome_state.address_focused = false;
                    if let Some(window) = self.window.as_ref() {
                        window.set_title(&self.tabs[idx].title);
                    }
                    self.redraw();
                } else if prev.is_some() {
                    self.redraw();
                }
            }
            WindowEvent::Resized(_) | WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }
}

/// Opens a native `winit` window and renders `html` using Stylo, Parley, Taffy, and Vello.
pub fn run_window(title: impl Into<String>, html: impl Into<String>) -> Result<(), String> {
    run_window_with_base(title, html, None)
}

/// Same as [`run_window`] with an optional `base_dir` for safe relative local image loading.
pub fn run_window_with_base(
    title: impl Into<String>,
    html: impl Into<String>,
    base_dir: Option<PathBuf>,
) -> Result<(), String> {
    run_window_with_options(title, html, base_dir, ThemeKind::Light)
}

/// Opens a native `winit` window with optional local `base_dir` and initial chrome [`ThemeKind`].
///
/// Press `F2` at runtime to cycle `Light → Dark → HighContrast → Light`.
pub fn run_window_with_options(
    title: impl Into<String>,
    html: impl Into<String>,
    base_dir: Option<PathBuf>,
    theme: ThemeKind,
) -> Result<(), String> {
    run_window_with_source(title, html, base_dir, None, theme)
}

/// Same as [`run_window_with_options`] with an optional `source_path` so clicking `Reload` or
/// pressing `F5` re-reads the local HTML file from disk.
pub fn run_window_with_source(
    title: impl Into<String>,
    html: impl Into<String>,
    base_dir: Option<PathBuf>,
    source_path: Option<PathBuf>,
    theme: ThemeKind,
) -> Result<(), String> {
    let title = title.into();
    let address_text = source_path
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| title.clone());
    run_window_with_tabs(
        vec![WindowTab {
            title,
            address_text,
            html: html.into(),
            base_dir,
            source_path,
        }],
        theme,
    )
}

/// Opens a native `winit` window with one or more tabs, clickable tab switching, `Tab` cycling,
/// `Reload`/`F5`, editable local-path address bar, and `F2` live theme cycling.
pub fn run_window_with_tabs(tabs: Vec<WindowTab>, theme: ThemeKind) -> Result<(), String> {
    if tabs.is_empty() {
        return Err("at least one tab is required".to_owned());
    }
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = BrowserWindowApp {
        tabs,
        active_tab: 0,
        modifiers: ModifiersState::default(),
        theme,
        chrome_state: ChromeInteractionState {
            can_go_back: false,
            can_go_forward: false,
            ..ChromeInteractionState::default()
        },
        text_engine: TextEngine::new(),
        window: None,
        surface: None,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}
