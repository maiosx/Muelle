//! Glass windows of OTHER processes of ours: which of them a process leaves out of its own capture.
//!
//! THE PROBLEM THIS SOLVES. A capture session's exclusion list is per process (`wgc.rs`): it holds the glass windows this process
//! attached and its popups. Every other window is in the picture, a glass window of another process too, and that window's glass is a
//! picture of the screen behind IT. Two glass windows of two processes (two instance groups, a test copy, the dock and a file window)
//! that lie over each other therefore read each other: the front window's backdrop holds the back window's glass, which holds the front
//! window's glass, one frame older, and so on. The glass's grade (saturation above one, a contrast, a tint) is a gain above one on the
//! colours, and its dispersion shifts the red and the blue channel one way and the other every time round, so after a few dozen frames
//! the overlap is a flat saturated red, going over magenta into a flat blue, instead of a blurred picture. Inside one process this
//! cannot happen: all its glass windows are in the exclusion list, so each sees the screen behind all of them.
//!
//! THE RULE. A window X of another process is left out of this process's capture when it lies ABOVE one of this process's glass windows
//! W in the z order and near it (its rectangle meets W's, grown by the margin the glass reads around itself). The window that is
//! above is then seen by the window below it as nothing (the screen behind it), and sees the window below as it is shown. Two such
//! windows never read each other, so there is no loop, and where a glass window is over another one it shows that window as the user
//! sees it, blurred like anything else. Why this order and not the other: what is below is hidden by what is above, so taking the upper
//! window out of the lower one's picture only changes the lower glass at the edge of the overlap, through its frost; the upper glass is
//! the one that has to show the lower window. Windows that are not near each other do not enter the lists, so a click that only
//! brings one of two side by side windows to the front sends nothing.
//!
//! No cycle can form with more windows: a window's picture holds only windows of other processes that are not above (and near) any of
//! its process's glass windows, and so lie below its process's lowest glass window, and the same holds for each of those in turn: the
//! lowest window of the chain goes down at every step.
//!
//! THE CHANGE OF AN ORDER. Two processes scan on clocks of their own, so when a window is brought to the front one of them learns it
//! before the other. Adding a window to the list is immediate, taking one out waits `HOLD`: during a change both leave each other out
//! for a moment (a window shows what is behind both, which is what a glass over a glass of the same process always shows), and never
//! neither (a loop). `Foreign::update` is that rule and a test steps two clocks through every phase and a send latency up to 100 ms;
//! another test shows that without the hold some phases do loop.
//!
//! WHAT EACH PATH SHOWS. Session capture, windows of two processes: the front glass shows the back window as the user sees it, blurred
//! (the back window, below, shows what is behind the front one, which is hidden under it anyway). Two glass windows of ONE process: both
//! are in the process's list, so each shows what is behind both (one capture and one list per process cannot give two pictures); no loop.
//! Desktop Duplication: every glass window carries `WDA_EXCLUDEFROMCAPTURE`, so nobody's capture holds any of them: what is behind both
//! again, no loop, and nothing here is used. If the capture service refuses a list that has windows of other processes, the list is sent
//! without them (`send_list`): the old picture (and the old loop) for that session, never a session that falls back to Desktop
//! Duplication. A build without the mark (an older rustyfiles that still runs, a dock that outlived an update) is not seen: its windows
//! are not left out and it does not leave ours out, so against such a process the loop of old remains until it is restarted.
//!
//! HOW A PROCESS KNOWS THE OTHERS. Every glass window carries a window property (`PROP`, the value is its process id) from the moment
//! it is attached until its glass ends. A window property lives and dies with its window, so there is nothing to clean up after a crash
//! and a handle that is handed to another window later does not carry it. The engine looks at the top-level windows (`scan`, one
//! `GetPropW` per window and only a rectangle for the few that carry the property) every `SCAN_EVERY` while some glass is seen.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GCW_ATOM, GetClassLongPtrW, GetPropW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, RemovePropW, SetPropW};
use windows::core::{BOOL, w};

use super::geom::Rc;

/// The window property glass windows carry. The version is in the name: another meaning of the value would be another name.
macro_rules! prop {
    () => {
        w!("rustyfiles.glass.v1")
    };
}

/// How often the engine looks at the other processes' windows while some glass is seen. A new window of another process is left out
/// of the capture at most this long (plus the engine's own turn, and one send of the list) after it showed. The turn is at most the
/// quiet wait of 100 ms while no glass is in front (`rest::BEHIND_QUIET_WAIT_MS`, `rest::quiet_wait_ms`), whether or not a glass
/// window of another process is known: such a window is then noticed up to about 200 ms after it showed, still inside `HOLD`.
/// This was 50 ms, which kept every glass process (the main window, the dock, DirectLook) turning and walking the top-level
/// windows 20 times a second on a static desktop for as long as another process's glass existed, which in this app is always.
pub(super) const SCAN_EVERY: Duration = Duration::from_millis(100);

/// How long a window that no longer has to be left out stays in the list. Two processes scan on their own clocks, so after a window
/// went to the front, the process that now has to START leaving the other out learns it up to one scan (plus a turn and a send) after
/// the process that now has to STOP does. If the stopping one let go at once, both pictures would hold each other for that time (the
/// very loop this file prevents, a flash on every change of the z order). Letting go only after this long makes the order the safe
/// one: both leave each other out for a moment (a window shows what is behind both, as inside one process), never neither. It is far
/// more than the latency of a start (`SCAN_EVERY` + the engine's turn, 100 ms, + a send of a few ms); a test steps both clocks
/// through it, with a latency up to 100 ms.
pub(super) const HOLD: Duration = Duration::from_millis(250);

/// Marks a window as one that has glass (`true`) or takes the mark off. Cheap, from any thread; a handle that is not a window of this
/// process is left alone.
pub(crate) fn mark(hwnd: isize, on: bool) {
    unsafe {
        let h = HWND(hwnd as *mut _);
        let mut pid = 0u32;
        if hwnd == 0 || GetWindowThreadProcessId(h, Some(&mut pid)) == 0 || pid != GetCurrentProcessId() {
            return;
        }
        if on {
            let _ = SetPropW(h, prop!(), Some(HANDLE(pid as usize as *mut _)));
        } else {
            let _ = RemovePropW(h, prop!());
        }
    }
}

/// Whether the window carries the mark (any process's: the property can be read across processes).
pub(super) fn is_marked(h: HWND) -> bool {
    unsafe { !GetPropW(h, prop!()).is_invalid() }
}

/// One window in the z order, as the pure rule sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    pub hwnd: isize,
    /// A glass window of this process (otherwise: of another process of ours).
    pub mine: bool,
    /// Where it is on the screen.
    pub rect: Rc,
}

/// The windows of other processes that this process leaves out of its capture: of the entries given from the TOP of the z order down,
/// every foreign one that lies above one of ours and, grown by `margin` px on every side, meets it. See the module docs for why.
pub(super) fn foreign_above(order: &[Entry], margin: i32) -> BTreeSet<isize> {
    let grow = |r: Rc| Rc::new(r.l.saturating_sub(margin), r.t.saturating_sub(margin), r.r.saturating_add(margin), r.b.saturating_add(margin));
    let mut out = BTreeSet::new();
    for (i, e) in order.iter().enumerate().filter(|(_, e)| !e.mine) {
        let near = grow(e.rect);
        if order[i + 1..].iter().any(|m| m.mine && near.meets(&m.rect)) {
            out.insert(e.hwnd);
        }
    }
    out
}

/// The windows of other processes this process is leaving out, with the delay for taking one out again (see `HOLD`).
#[derive(Default)]
pub(super) struct Foreign {
    set: BTreeSet<isize>,
    /// Listed windows that the rule no longer wants, and since when.
    leaving: BTreeMap<isize, Instant>,
    /// Another hold than `HOLD` (a test that shows what no hold does).
    hold: Option<Duration>,
}

impl Foreign {
    #[cfg(test)]
    fn with_hold(hold: Duration) -> Foreign {
        Foreign { hold: Some(hold), ..Foreign::default() }
    }

    fn hold(&self) -> Duration {
        self.hold.unwrap_or(HOLD)
    }

    pub(super) fn set(&self) -> &BTreeSet<isize> {
        &self.set
    }

    /// Takes in what the rule wants now: a window that is wanted is listed at once; one that is not wanted any more leaves `hold` after
    /// it was first seen unwanted, or at once when it is no window any more (its number could be handed to somebody else's window,
    /// which would then be cut out of the picture). Returns whether the set changed.
    pub(super) fn update(&mut self, wanted: &BTreeSet<isize>, now: Instant, mut exists: impl FnMut(isize) -> bool) -> bool {
        let mut changed = false;
        for &h in wanted {
            self.leaving.remove(&h);
            changed |= self.set.insert(h);
        }
        let unwanted: Vec<isize> = self.set.iter().copied().filter(|h| !wanted.contains(h)).collect();
        for h in unwanted {
            let since = *self.leaving.entry(h).or_insert(now);
            if now.saturating_duration_since(since) >= self.hold() || !exists(h) {
                self.set.remove(&h);
                self.leaving.remove(&h);
                changed = true;
            }
        }
        changed
    }
}

/// Which windows that are not this process's own a sent list carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum With {
    /// The glass windows of our other processes and the menus of any program.
    All,
    /// Only the glass windows of our other processes.
    Glass,
    /// None of them.
    None,
}

/// What a session was refused, remembered for its life.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Refused {
    /// A list with a menu of some program in it.
    pub menus: bool,
    /// A list with a glass window of another process of ours in it.
    pub glass: bool,
}

/// Sends an exclusion list that may hold windows of other processes. The capture service is not documented to honour a handle that
/// belongs to another process; when a send that carried such windows is refused, the list is sent again with less and `refused`
/// remembers what was refused, so a refusal costs the picture (the loop, or a menu in the glass, is back) but never the session: an
/// error here would make the engine give up the session backend, which hides every glass window from screenshots and recordings.
/// The steps are apart on purpose: a menu belongs to ANY program (an elevated one too), and a list refused because of one must not
/// take the glass windows of our own processes out with it. `send(with)` makes one call. An error of the send with none of them is
/// returned as it is.
pub(super) fn send_list<T, E>(refused: &mut Refused, has_glass: bool, has_menus: bool, mut send: impl FnMut(With) -> Result<T, E>) -> Result<T, E> {
    let glass = has_glass && !refused.glass;
    if has_menus && !refused.menus {
        match send(With::All) {
            Ok(v) => return Ok(v),
            // (a list that fails with nothing foreign in it either is a broken session, not a refusal: found out below)
            Err(_) if glass => match send(With::Glass) {
                Ok(v) => {
                    refused.menus = true;
                    log::warn!("glass: the capture service refused an exclusion list with another program's menu; menus stay in the picture for this session");
                    return Ok(v);
                }
                Err(_) => {
                    let v = send(With::None)?;
                    *refused = Refused { menus: true, glass: true };
                    log::warn!("glass: the capture service refused an exclusion list with windows of other processes; leaving them out is off for this session");
                    return Ok(v);
                }
            },
            Err(_) => {
                let v = send(With::None)?;
                refused.menus = true;
                log::warn!("glass: the capture service refused an exclusion list with another program's menu; menus stay in the picture for this session");
                return Ok(v);
            }
        }
    }
    if !glass {
        return send(With::None);
    }
    match send(With::Glass) {
        Ok(v) => Ok(v),
        Err(_) => {
            let v = send(With::None)?;
            refused.glass = true;
            log::warn!("glass: the capture service refused an exclusion list with windows of other processes; leaving them out is off for this session");
            Ok(v)
        }
    }
}

/// The class of a popup menu's window (`#32768`): every program's menus have it, the tray menus that open over the dock among them.
const MENU_CLASS_ATOM: usize = 0x8000;

struct Walk<'a> {
    mine: &'a BTreeSet<isize>,
    pid: u32,
    out: Vec<Entry>,
    /// The entries of `out` that are menus.
    menus: BTreeSet<isize>,
}

unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
    let w = unsafe { &mut *(lp.0 as *mut Walk) };
    let key = h.0 as isize;
    let mine = w.mine.contains(&key);
    unsafe {
        // A popup menu of ANY program, this one included, is taken like a glass window of another process: it stands in front of the
        // glass (a tray menu over the dock's island) and nobody can register it, the menu being Windows' own window in its owner's
        // process. Without this the glass shows the menu again, bent, around the menu (seen with
        // DirectLook's tray menu over the dock).
        let menu = !mine && GetClassLongPtrW(h, GCW_ATOM) & 0xFFFF == MENU_CLASS_ATOM;
        // the property first: it is the cheap test that rules out nearly every window of the desktop
        if !mine && !menu && !is_marked(h) {
            return BOOL(1);
        }
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return BOOL(1);
        }
        if menu {
            w.menus.insert(key);
        } else if !mine {
            let mut pid = 0u32;
            if GetWindowThreadProcessId(h, Some(&mut pid)) == 0 || pid == w.pid {
                // a window of this very process that carries the mark but is not one the engine holds: it is not "another process"
                return BOOL(1);
            }
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_ok() {
            w.out.push(Entry { hwnd: key, mine, rect: Rc::new(r.left, r.top, r.right, r.bottom) });
        }
    }
    BOOL(1)
}

/// The visible glass windows of this process (`mine`) and of other processes, and the open popup menus of any program (entries that
/// are not `mine`, named again in the second value), from the top of the z order down. Reads windows only.
pub(super) fn scan(mine: &BTreeSet<isize>) -> (Vec<Entry>, BTreeSet<isize>) {
    let mut walk = Walk { mine, pid: unsafe { GetCurrentProcessId() }, out: Vec::new(), menus: BTreeSet::new() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut walk as *mut Walk as isize));
    }
    (walk.out, walk.menus)
}

unsafe extern "system" fn collect_marked_pid(h: HWND, lp: LPARAM) -> BOOL {
    let pids = unsafe { &mut *(lp.0 as *mut BTreeSet<u32>) };
    unsafe {
        if is_marked(h) {
            let mut pid = 0u32;
            if GetWindowThreadProcessId(h, Some(&mut pid)) != 0 && pid != 0 {
                pids.insert(pid);
            }
        }
    }
    BOOL(1)
}

/// Process IDs of all processes that currently own at least one marked glass window.
pub(super) fn marked_pids() -> BTreeSet<u32> {
    let mut pids = BTreeSet::new();
    unsafe {
        let _ = EnumWindows(Some(collect_marked_pid), LPARAM(&mut pids as *mut BTreeSet<u32> as isize));
    }
    pids
}
