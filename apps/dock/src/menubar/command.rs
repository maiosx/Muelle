//! A command line in place of the bar. Right-clicking or scrolling on the
//! icon before the app's name turns the bar into it: the keyboard types into
//! it, Enter opens an administrator PowerShell window running the command
//! (Windows asks for consent), and Escape or a click elsewhere puts the bar
//! back.

use super::{
    Gfx, HEIGHT, Look, MenuBar, SIDE_MARGIN, Span,
    keyboard::MusicKeyboard,
    paint::{add_rounded_box, add_visual, rgba},
    window::{HitZones, set_hit_zones},
};
use crate::gfx::Ink;
use anyhow::Result;
use muelle_search::{
    input::{Edit, Typing, edit_key},
    textfield::TextField,
};
use windows::{
    UI::Composition::{ContainerVisual, VisualCollection},
    Win32::{Foundation::POINT, UI::Input::KeyboardAndMouse::VIRTUAL_KEY},
    core::Interface,
};
use windows_numerics::{Vector2, Vector3};

/// The longest command that can be typed.
const MAX_COMMAND: usize = 1024;
/// How many past commands Up can reach.
const MAX_HISTORY: usize = 100;
/// How far past the icon's middle the corner that opens the line reaches,
/// in DIPs: the icon, its gap and the pointer's slop.
const ICON_REACH: f32 = 14.0;

impl MenuBar {
    /// Whether `x`, `y` (window pixels) are on the icon before the app's
    /// name, or the screen's corner beside it.
    fn command_icon_at(&self, x: f32, y: f32) -> bool {
        let scale = self.look.as_ref().map_or(1.0, |look| look.scale);
        y >= 0.0
            && y < HEIGHT * scale
            && x >= 0.0
            && self
                .icon_center
                .is_some_and(|(center, _)| x < center + ICON_REACH * scale)
    }

    /// Turns the bar into the command line, if the keyboard can be had.
    pub fn open_command(&mut self, gfx: &Gfx) -> Result<()> {
        if self.command.is_some() || self.mirror.is_some() {
            return Ok(());
        }
        self.dismiss_island(gfx)?;
        // The user's own gesture just happened, so Windows allows this.
        self.keyboard = MusicKeyboard::acquire(self.hwnd);
        if self.keyboard.is_none() {
            return Ok(());
        }
        self.command = Some(TextField::default());
        self.command_typing = Typing::default();
        self.command_recall = None;
        self.command_draft.clear();
        self.refresh(gfx)
    }

    /// Puts the bar back and returns the keyboard to the app it came from.
    pub fn close_command(&mut self, gfx: &Gfx) -> Result<()> {
        if self.command.take().is_none() {
            return Ok(());
        }
        self.keyboard = None;
        self.refresh(gfx)
    }

    /// A right click at `x`, `y`: opens the line on the icon.
    pub fn context_command_at(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<bool> {
        if !self.command_icon_at(x, y) {
            return Ok(false);
        }
        self.open_command(gfx)?;
        Ok(true)
    }

    /// The wheel turned at `point` (screen pixels): opens the line on the icon.
    pub fn scroll_command_at(&mut self, gfx: &Gfx, point: POINT, _delta: i16) -> Result<bool> {
        let x = (point.x - self.bounds.left) as f32;
        let y = (point.y - self.bounds.top) as f32;
        if self.command.is_some() {
            // While it is open the wheel on the bar does nothing else.
            return Ok(self.command_icon_at(x, y));
        }
        if !self.command_icon_at(x, y) {
            return Ok(false);
        }
        self.open_command(gfx)?;
        Ok(true)
    }

    fn command_has_keyboard(&self) -> bool {
        self.keyboard
            .as_ref()
            .is_some_and(MusicKeyboard::owns_focus)
    }

    /// The keyboard left the bar: the line closes.
    pub(super) fn command_focus_lost(&mut self, gfx: &Gfx) -> Result<()> {
        if self.command.is_some() && !self.command_has_keyboard() {
            return self.close_command(gfx);
        }
        Ok(())
    }

    pub(super) fn command_key(&mut self, gfx: &Gfx, key: u16) -> Result<()> {
        if !self.command_has_keyboard() {
            return Ok(());
        }
        match key {
            // Escape.
            0x1b => return self.close_command(gfx),
            // Enter.
            0x0d => {
                let command = self
                    .command
                    .as_ref()
                    .map(TextField::text)
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                if command.is_empty() {
                    return Ok(());
                }
                if self.command_history.last() != Some(&command) {
                    self.command_history.push(command.clone());
                    if self.command_history.len() > MAX_HISTORY {
                        self.command_history.remove(0);
                    }
                }
                self.close_command(gfx)?;
                // Windows' consent prompt blocks until answered.
                std::thread::spawn(move || {
                    if let Err(error) = muelle_shell::admin_terminal::run_as_administrator(&command)
                    {
                        muelle_shell::log::line(&format!("línea de comandos: {error:?}"));
                    }
                });
                return Ok(());
            }
            // Up and Down: back and forward through the commands run before.
            0x26 => return self.recall_command(gfx, true),
            0x28 => return self.recall_command(gfx, false),
            _ => {}
        }
        let Some(field) = self.command.as_mut() else {
            return Ok(());
        };
        match edit_key(field, VIRTUAL_KEY(key), self.hwnd) {
            Edit::Changed => {
                self.command_recall = None;
                self.refresh(gfx)
            }
            Edit::Moved => self.refresh(gfx),
            Edit::Ignored => Ok(()),
        }
    }

    /// Shows the previous (`older`) or next command of the history in the
    /// line. Past the newest, the text typed before stepping in returns.
    fn recall_command(&mut self, gfx: &Gfx, older: bool) -> Result<()> {
        let count = self.command_history.len();
        let next = match (self.command_recall, older) {
            (_, _) if count == 0 => return Ok(()),
            (None, true) => {
                self.command_draft = self
                    .command
                    .as_ref()
                    .map(TextField::text)
                    .unwrap_or_default();
                Some(count - 1)
            }
            (None, false) => return Ok(()),
            (Some(index), true) => Some(index.saturating_sub(1)),
            (Some(index), false) if index + 1 < count => Some(index + 1),
            (Some(_), false) => None,
        };
        self.command_recall = next;
        let text = match next {
            Some(index) => self.command_history[index].clone(),
            None => std::mem::take(&mut self.command_draft),
        };
        if let Some(field) = self.command.as_mut() {
            field.clear();
            field.insert(&text);
        }
        self.refresh(gfx)
    }

    pub(super) fn command_char(&mut self, gfx: &Gfx, unit: u16) -> Result<()> {
        if !self.command_has_keyboard() {
            return Ok(());
        }
        let Some(text) = self.command_typing.unit(unit) else {
            return Ok(());
        };
        let Some(field) = self.command.as_mut() else {
            return Ok(());
        };
        if field.text().chars().count() < MAX_COMMAND || field.selected_text().is_some() {
            field.insert(&text);
            self.command_recall = None;
            self.refresh(gfx)?;
        }
        Ok(())
    }

    /// Builds the bar as the command line: the bar's own material, a prompt
    /// and the text typed so far, with nothing else on it.
    pub(super) fn build_command_line(
        &mut self,
        gfx: &Gfx,
        look: &Look,
        field: &TextField,
        root: &ContainerVisual,
        layers: &VisualCollection,
    ) -> Result<()> {
        let c = &gfx.compositor;
        let scale = look.scale;
        let px = |logical: f32| (logical * scale).round();
        let screen = look.screen;
        let (width, height) = ((screen.right - screen.left) as f32, px(HEIGHT));
        let ink = if look.light { Ink::Dark } else { Ink::Light };
        let caret_color = if look.light {
            rgba(0, 0, 0, 230)
        } else {
            rgba(255, 255, 255, 240)
        };

        let prompt = gfx.text_brush_fitted(">_", scale, 13.0, true, ink, px(40.0))?;
        let left = px(SIDE_MARGIN);
        add_visual(
            c,
            layers,
            &prompt.brush.cast()?,
            left,
            ((height - prompt.height) / 2.0).round(),
            prompt.width,
            prompt.height,
        )?;
        let text_left = left + prompt.width + px(10.0);
        let text_width = (width - text_left - px(SIDE_MARGIN)).max(px(24.0));
        let text = field.text();
        if text.is_empty() {
            let hint = gfx.text_brush_fitted(
                "Type a command to run as administrator",
                scale,
                13.0,
                false,
                ink,
                text_width,
            )?;
            add_visual(
                c,
                layers,
                &hint.brush.cast()?,
                text_left,
                ((height - hint.height) / 2.0).round(),
                hint.width,
                hint.height,
            )?
            .SetOpacity(0.48)?;
            let caret_height = px(15.0).min(height - px(8.0));
            add_visual(
                c,
                layers,
                &c.CreateColorBrushWithColor(caret_color)?.cast()?,
                text_left,
                (height - caret_height) / 2.0,
                px(1.5).max(1.0),
                caret_height,
            )?;
        } else {
            let line = gfx.editable_text_brush(
                &text,
                scale,
                13.0,
                ink,
                field.caret_utf16(),
                field.selection_utf16(),
            )?;
            // A line longer than the bar scrolls to keep the caret in view.
            let scroll = if line.caret_x > text_width {
                (line.caret_x - text_width + px(2.0)).max(0.0)
            } else {
                0.0
            };
            let clip = c.CreateContainerVisual()?;
            clip.SetOffset(Vector3::new(text_left, 0.0, 0.0))?;
            clip.SetSize(Vector2::new(text_width, height))?;
            clip.SetClip(&c.CreateInsetClip()?)?;
            layers.InsertAtTop(&clip)?;
            let inside = clip.Children()?;
            let top = ((height - line.height) / 2.0).round();
            if let Some((start, end)) = line.selection {
                let fill = if look.light {
                    rgba(0, 103, 192, 78)
                } else {
                    rgba(64, 156, 255, 118)
                };
                add_rounded_box(
                    c,
                    &inside,
                    start - scroll,
                    (top - px(1.0)).max(px(2.0)),
                    (end - start).max(px(2.0)),
                    (line.height + px(2.0)).min(height - px(4.0)),
                    px(3.0),
                    fill,
                    None,
                )?;
            }
            add_visual(
                c,
                &inside,
                &line.brush.cast()?,
                -scroll,
                top,
                line.width,
                line.height,
            )?
            .SetOpacity(0.95)?;
            if line.selection.is_none() {
                let caret_width = px(1.5).max(1.0);
                let caret_height = line.height.clamp(px(13.0), height - px(8.0));
                add_visual(
                    c,
                    &inside,
                    &c.CreateColorBrushWithColor(caret_color)?.cast()?,
                    (line.caret_x - scroll).clamp(0.0, (text_width - caret_width).max(0.0)),
                    (height - caret_height) / 2.0,
                    caret_width,
                    caret_height,
                )?;
            }
        }

        // Nothing of the usual bar is on screen to click or to draw over.
        self.zones.clear();
        self.island_hits.clear();
        self.icon_center = None;
        self.volume_controls = None;
        self.progress_controls = None;
        self.usage_viewport = None;
        self.library_viewport = None;
        self.library_list_hit = None;
        self.library_search_hit = None;
        self.panel_visual = None;
        self.triggers_span = Span::default();
        self.usage_span = Span::default();
        self.walk_span = Span::default();
        self.icon_row_span = Span::default();
        self.previous_reveal = self.merged_clip.take().map(|clip| clip.open);
        self.panel_span = Span::default();

        self.surface.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        let contents = self.surface.Children()?;
        contents.RemoveAll()?;
        contents.InsertAtTop(root)?;
        self.visual_height = height as i32;
        self.bounds = windows::Win32::Foundation::RECT {
            bottom: screen.top + height as i32,
            ..screen
        };
        self.scale = scale;
        set_hit_zones(
            self.hwnd.0 as isize,
            Some(HitZones {
                bar_top: screen.top,
                bar_bottom: screen.top + height as i32,
                triggers: (screen.left, screen.left),
                usage: (screen.left, screen.left),
                panel: (screen.left, screen.left),
                panel_bottom: screen.top + height as i32,
                speaker: (screen.left, screen.left),
            }),
        );
        self.place()
    }
}
