//! A small widget over a full-screen game: the battery of the headphones and
//! the other accessories that are connected. It is a window of its own, in
//! the top right corner, that never takes a click or the focus, and it goes
//! when the game does.

use super::{
    Gfx, MenuBar,
    controllers::{self, Maker},
    glyph,
    paint::{add_rounded_box, add_visual, rgba},
};
use crate::gfx::Ink;
use anyhow::Result;
use muelle_shell::accessories::{Kind, State};
use windows::{
    UI::Composition::Desktop::DesktopWindowTarget,
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, WinRT::Composition::ICompositorDesktopInterop},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_SHOWNOACTIVATE,
            ShowWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
            WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
        },
    },
    core::{HSTRING, Interface, w},
};
use windows_numerics::Vector2;

/// The most accessories the widget lists.
const MAX_ROWS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Accessory(Kind),
    Controller(Maker),
}

/// One accessory or controller of the widget.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    kind: RowKind,
    percent: Option<u8>,
    charging: bool,
    /// What it says beside the battery.
    text: String,
}

pub(super) struct GameOverlay {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    /// What it shows, and where: the screen's right and top edges, and its
    /// scale.
    rows: Vec<Row>,
    anchor: (i32, i32),
    scale: f32,
}

impl GameOverlay {
    fn new(gfx: &Gfx, anchor: (i32, i32), scale: f32, rows: Vec<Row>) -> Result<Self> {
        let c = &gfx.compositor;
        let px = |logical: f32| (logical * scale).round();
        let ink = Ink::Light;

        struct Line {
            icon: crate::gfx::LabelBrush,
            battery: Option<crate::gfx::LabelBrush>,
            text: crate::gfx::LabelBrush,
        }
        let mut lines = Vec::with_capacity(rows.len());
        for row in &rows {
            let icon = match row.kind {
                RowKind::Accessory(Kind::Headset) => glyph::HEADSET,
                RowKind::Accessory(Kind::Mouse) => glyph::MOUSE,
                RowKind::Accessory(Kind::Keyboard) => glyph::KEYBOARD,
                RowKind::Controller(_) => glyph::GAMEPAD,
            };
            lines.push(Line {
                icon: gfx.glyph_brush(&[(icon, 1.0)], scale, ink)?,
                battery: row
                    .percent
                    .map(|percent| gfx.battery_brush(percent, row.charging, false, scale, ink))
                    .transpose()?,
                text: gfx.text_brush(&row.text, scale, false, ink)?,
            });
        }

        let padding = px(9.0);
        let row_height = px(26.0);
        let row_gap = px(2.0);
        let icon_width = lines.iter().map(|line| line.icon.width).fold(0.0, f32::max);
        let battery_width = px(26.0);
        let text_width = lines.iter().map(|line| line.text.width).fold(0.0, f32::max);
        let width = padding * 2.0 + icon_width + px(8.0) + battery_width + px(6.0) + text_width;
        let height = padding * 2.0
            + row_height * lines.len() as f32
            + row_gap * lines.len().saturating_sub(1) as f32;
        let right = anchor.0 - px(16.0) as i32;
        let top = anchor.1 + px(14.0) as i32;
        let rect = RECT {
            left: right - width as i32,
            top,
            right,
            bottom: top + height as i32,
        };

        let hwnd = create_window(rect)?;
        let built = || -> Result<DesktopWindowTarget> {
            // SAFETY: `hwnd` is the live window created above.
            let target = unsafe {
                c.cast::<ICompositorDesktopInterop>()?
                    .CreateDesktopWindowTarget(hwnd, true)?
            };
            let root = c.CreateContainerVisual()?;
            root.SetSize(Vector2 {
                X: (rect.right - rect.left) as f32,
                Y: (rect.bottom - rect.top) as f32,
            })?;
            let layers = root.Children()?;
            add_rounded_box(
                c,
                &layers,
                0.0,
                0.0,
                (rect.right - rect.left) as f32,
                (rect.bottom - rect.top) as f32,
                px(12.0),
                rgba(16, 16, 18, 206),
                Some(rgba(255, 255, 255, 30)),
            )?;
            for (index, line) in lines.iter().enumerate() {
                let top = padding + index as f32 * (row_height + row_gap);
                let middle = |item: f32| top + ((row_height - item) / 2.0).round();
                let mut x = padding;
                add_visual(
                    c,
                    &layers,
                    &line.icon.brush.cast()?,
                    x,
                    middle(line.icon.height),
                    line.icon.width,
                    line.icon.height,
                )?;
                x += icon_width + px(8.0);
                if let Some(battery) = &line.battery {
                    add_visual(
                        c,
                        &layers,
                        &battery.brush.cast()?,
                        x,
                        middle(battery.height),
                        battery.width,
                        battery.height,
                    )?;
                }
                x += battery_width + px(6.0);
                add_visual(
                    c,
                    &layers,
                    &line.text.brush.cast()?,
                    x,
                    middle(line.text.height),
                    line.text.width,
                    line.text.height,
                )?;
            }
            target.SetRoot(&root)?;
            Ok(target)
        };
        let target = match built() {
            Ok(target) => target,
            Err(error) => {
                // SAFETY: Our own window, created above.
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return Err(error);
            }
        };
        // SAFETY: Our own window; shown without taking the focus.
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Ok(Self {
            hwnd,
            _target: target,
            rows,
            anchor,
            scale,
        })
    }

    fn shows(&self, rows: &[Row], anchor: (i32, i32), scale: f32) -> bool {
        self.rows == rows && self.anchor == anchor && self.scale == scale
    }
}

impl Drop for GameOverlay {
    fn drop(&mut self) {
        // SAFETY: Our own window, destroyed once.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

impl MenuBar {
    /// Shows the widget while a full-screen game is up (`game` is its screen
    /// and the screen's scale) and there are accessories or controllers to
    /// list, and takes it away otherwise.
    pub fn sync_game_overlay(&mut self, gfx: &Gfx, game: Option<(RECT, f32)>) {
        let rows = game.and_then(|_| self.overlay_rows());
        let (Some((screen, scale)), Some(rows)) = (game, rows) else {
            self.game_overlay = None;
            return;
        };
        let anchor = (screen.right, screen.top);
        if self
            .game_overlay
            .as_ref()
            .is_some_and(|overlay| overlay.shows(&rows, anchor, scale))
        {
            return;
        }
        self.game_overlay = None;
        match GameOverlay::new(gfx, anchor, scale, rows) {
            Ok(overlay) => self.game_overlay = Some(overlay),
            Err(error) => muelle_shell::log::line(&format!("accesorios sobre el juego: {error:#}")),
        }
    }

    /// What is connected now: headphones first, then the controllers, the
    /// mouse and the keyboard.
    fn overlay_rows(&mut self) -> Option<Vec<Row>> {
        let mut rows: Vec<Row> = Vec::new();
        if let Some(monitor) = &self.accessories {
            // The readings are kept current while the monitor is told the
            // bar is on screen; the bar hides for a game, the widget stands
            // in for it.
            monitor.set_visible(true);
            let snapshot = monitor.snapshot();
            if snapshot.state == State::Ready {
                rows.extend(
                    snapshot
                        .devices
                        .iter()
                        .filter(|device| !device.conflicting)
                        .map(|device| Row {
                            kind: RowKind::Accessory(device.kind),
                            percent: device.percent,
                            charging: false,
                            text: device
                                .percent
                                .map_or_else(|| "—".to_owned(), |percent| format!("{percent}%")),
                        }),
                );
            }
        }
        let readings = self
            .controllers
            .as_ref()
            .map(controllers::Watcher::readings)
            .unwrap_or_default();
        rows.extend(readings.into_iter().map(|controller| {
            let name = match controller.maker {
                Maker::Xbox => "Xbox",
                Maker::PlayStation => "PS5",
            };
            let value = match (controller.level, controller.percent) {
                (Some(level), _) => level.to_owned(),
                (None, Some(percent)) => format!("{percent}%"),
                (None, None) => "—".to_owned(),
            };
            Row {
                kind: RowKind::Controller(controller.maker),
                percent: controller.percent,
                charging: controller.charging,
                text: format!("{value} · {name}"),
            }
        }));
        rows.sort_by_key(|row| match row.kind {
            RowKind::Accessory(Kind::Headset) => 0,
            RowKind::Controller(_) => 1,
            RowKind::Accessory(Kind::Mouse) => 2,
            RowKind::Accessory(Kind::Keyboard) => 3,
        });
        rows.truncate(MAX_ROWS);
        (!rows.is_empty()).then_some(rows)
    }
}

/// A window that never takes a click or the focus, above full-screen apps.
fn create_window(rect: RECT) -> Result<HWND> {
    static CLASS: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    let class = w!("MuelleGameOverlay");
    // SAFETY: The class is registered once; the window is destroyed by
    // `GameOverlay::drop`, or by the caller if building its contents fails.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        CLASS.get_or_init(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(overlay_proc),
                hInstance: instance.into(),
                lpszClassName: class,
                ..Default::default()
            });
        });
        Ok(CreateWindowExW(
            WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            class,
            &HSTRING::new(),
            WS_POPUP,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance.into()),
            None,
        )?)
    }
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}
