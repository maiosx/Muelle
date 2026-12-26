//! HyperGlass on the Dock: the `rf-glass` engine bends and frosts the live
//! screen behind the Dock's plate. It draws under the Dock's own window, so
//! the plate Muelle paints steps aside while it runs, and comes back if the
//! graphics card or Windows cannot keep it up.

use std::sync::atomic::{AtomicBool, Ordering};

use rf_glass::{GlassOptions, GlassState, Shadow};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{KillTimer, SetTimer},
};

use super::{App, with_app};
use crate::scene::Scene;

/// The Settings switch (`Config::dock_hyperglass`).
static ENABLED: AtomicBool = AtomicBool::new(false);
/// How often a glass still starting is looked at again.
const STARTING_MS: u32 = 250;

pub(super) fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub(super) fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Puts the glass under the plate as `scene` last placed it, in `window`.
pub(super) fn sync(window: HWND, scene: &Scene) -> anyhow::Result<()> {
    let id = window.0 as isize;
    let Some(plate) = scene.plate().filter(|_| enabled()) else {
        rf_glass::detach(id);
        return scene.set_plate_painted(true);
    };
    let options = GlassOptions {
        dark: plate.dark,
        radius_px: Some(plate.radius),
        cut_corners: true,
        // Off screen, an empty shape: no glass and no shadow peeking in.
        shape: Some(plate.shape),
        shadow: Some(Shadow::SOFT),
        notch_ear: None,
    };
    match rf_glass::state(id) {
        GlassState::Off => {
            rf_glass::attach_with(id, options);
            look_again();
        }
        GlassState::Starting => {
            rf_glass::set_options(id, options);
            look_again();
        }
        GlassState::Running => {
            if scene.glass_changed(options) {
                rf_glass::set_options(id, options);
            }
        }
        // Not retried every frame; switching HyperGlass off and on does.
        GlassState::Failed(_) => {}
    }
    scene.set_plate_painted(rf_glass::state(id) != GlassState::Running)
}

/// The engine starts on its own thread: a Dock at rest draws no frame that
/// would notice, so look again shortly.
fn look_again() {
    // SAFETY: A thread timer, delivered by this UI thread's message loop.
    unsafe {
        SetTimer(None, 0, STARTING_MS, Some(starting_timer));
    }
}

unsafe extern "system" fn starting_timer(_: HWND, _: u32, timer: usize, _: u32) {
    // SAFETY: `timer` is the thread timer that just fired.
    unsafe {
        let _ = KillTimer(None, timer);
    }
    with_app("hyperglass", App::sync_hyperglass);
}

impl App {
    pub(super) fn sync_hyperglass(&mut self) -> anyhow::Result<()> {
        if let Some(stage) = &self.stage {
            sync(self.visual, &stage.scene)?;
        }
        for mirror in &self.dock_mirrors {
            if let Some(stage) = &mirror.stage {
                sync(mirror.visual, &stage.scene)?;
            }
        }
        Ok(())
    }
}
