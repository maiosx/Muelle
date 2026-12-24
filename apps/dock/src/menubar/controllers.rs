//! The battery of the game controllers: Xbox ones through XInput, which has
//! four coarse levels, and PlayStation 5 ones (DualSense and DualSense Edge,
//! by USB or Bluetooth) from the report the controller itself sends, which
//! has a real percentage. Read on a thread of its own, which tells the bar
//! when something changed: nothing here ever touches the bar's thread.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use windows::{
    Devices::{
        Enumeration::{DeviceInformation, DeviceInformationKind},
        HumanInterfaceDevice::HidDevice,
    },
    Foundation::IPropertyValue,
    Win32::{
        Devices::HumanInterfaceDevice::{
            HIDP_CAPS, HidD_FreePreparsedData, HidD_GetFeature, HidD_GetInputReport,
            HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA,
        },
        Foundation::{GENERIC_READ, GENERIC_WRITE, HWND, LPARAM, WPARAM},
        Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
            OPEN_EXISTING,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::Input::XboxController::{
            BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL,
            BATTERY_LEVEL_LOW, BATTERY_LEVEL_MEDIUM, BATTERY_TYPE, BATTERY_TYPE_DISCONNECTED,
            BATTERY_TYPE_UNKNOWN, BATTERY_TYPE_WIRED, XINPUT_BATTERY_INFORMATION, XINPUT_STATE,
            XInputGetBatteryInformation, XInputGetState,
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::{GUID, HSTRING, Interface, Owned},
};
use windows_collections::IIterable;

/// How often the readings are taken.
const EVERY: Duration = Duration::from_secs(8);

// The same Windows properties the accessory reader uses for Bluetooth
// batteries (see `accessories/worker.rs`).
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const CONTAINER: &str = "System.Devices.ContainerId";
const AEP_CONTAINER: &str = "System.Devices.Aep.ContainerId";
const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const AEP: &str = "(System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\") AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True";
const NODES: &str = "System.Devices.ClassGuid:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR System.Devices.ClassGuid:=\"{745a17a0-74d3-11d0-b6fe-00a0c90f57da}\" OR System.Devices.ClassGuid:=\"{4d36e96c-e325-11ce-bfc1-08002be10318}\" OR System.Devices.DeviceInstanceId:~<\"BTHENUM\" OR System.Devices.DeviceInstanceId:~<\"BTHLE\" OR System.Devices.DeviceInstanceId:~<\"BTHHFENUM\"";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Maker {
    Xbox,
    PlayStation,
}

/// One controller that is connected and runs on a battery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Controller {
    pub maker: Maker,
    /// The charge, or what stands for it when only a level is known.
    pub percent: Option<u8>,
    pub charging: bool,
    /// The level in words, when the controller only reports levels.
    pub level: Option<&'static str>,
}

struct Shared {
    readings: Mutex<Vec<Controller>>,
    alive: AtomicBool,
}

pub(super) struct Watcher {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Watcher {
    /// Starts reading; `message` is posted to `window` when the readings change.
    pub(super) fn new(window: isize, message: u32) -> Self {
        let shared = Arc::new(Shared {
            readings: Mutex::new(Vec::new()),
            alive: AtomicBool::new(true),
        });
        let background = shared.clone();
        let worker = thread::Builder::new()
            .name("muelle-controllers".into())
            .spawn(move || run(&background, window, message))
            .ok();
        Self { shared, worker }
    }

    /// What was read last.
    pub(super) fn readings(&self) -> Vec<Controller> {
        self.shared
            .readings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.shared.alive.store(false, Ordering::Release);
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }
}

fn run(shared: &Shared, window: isize, message: u32) {
    // SAFETY: Balanced below, on this thread.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    while shared.alive.load(Ordering::Acquire) {
        let (bluetooth_xbox, bluetooth_playstation) = bluetooth();
        // A reading with a percentage wins over one without.
        let mut found = better(bluetooth_xbox, xbox());
        found.extend(better(playstation(), bluetooth_playstation));
        crate::accessories::lan::publish_controllers(
            found
                .iter()
                .enumerate()
                .map(|(index, pad)| {
                    let name = match pad.maker {
                        Maker::Xbox => "Xbox controller",
                        Maker::PlayStation => "PlayStation controller",
                    };
                    serde_json::json!({
                        "id": format!("controller:{name}:{index}"),
                        "name": name,
                        "kind": "controller",
                        "percent": pad.percent,
                        "level": pad.level,
                        "charging": pad.charging,
                    })
                })
                .collect(),
        );
        let changed = {
            let mut readings = shared
                .readings
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let changed = *readings != found;
            *readings = found;
            changed
        };
        if changed {
            // SAFETY: Posting to a window that may be gone is harmless.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(window as *mut core::ffi::c_void)),
                    message,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        thread::park_timeout(EVERY);
    }
    if com {
        // SAFETY: Balances the initialisation above.
        unsafe { CoUninitialize() };
    }
}

/// The Xbox controllers in XInput's four slots. A wired one has no battery
/// to show; one whose battery Windows cannot read is listed without a level.
fn xbox() -> Vec<Controller> {
    let mut found = Vec::new();
    for slot in 0..4u32 {
        let mut state = XINPUT_STATE::default();
        // SAFETY: Plain reads of XInput's slots into our own structures.
        let connected = unsafe { XInputGetState(slot, &mut state) } == 0;
        if !connected {
            continue;
        }
        let mut battery = XINPUT_BATTERY_INFORMATION {
            BatteryType: BATTERY_TYPE(0),
            BatteryLevel: BATTERY_LEVEL(0),
        };
        // SAFETY: As above.
        let read =
            unsafe { XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut battery) }
                == 0;
        if read
            && (battery.BatteryType == BATTERY_TYPE_WIRED
                || battery.BatteryType == BATTERY_TYPE_DISCONNECTED)
        {
            continue;
        }
        let (percent, level) = if !read || battery.BatteryType == BATTERY_TYPE_UNKNOWN {
            (None, None)
        } else if battery.BatteryLevel == BATTERY_LEVEL_EMPTY {
            (Some(5), Some("Empty"))
        } else if battery.BatteryLevel == BATTERY_LEVEL_LOW {
            (Some(25), Some("Low"))
        } else if battery.BatteryLevel == BATTERY_LEVEL_MEDIUM {
            (Some(60), Some("Medium"))
        } else if battery.BatteryLevel == BATTERY_LEVEL_FULL {
            (Some(100), Some("Full"))
        } else {
            (None, None)
        };
        found.push(Controller {
            maker: Maker::Xbox,
            percent,
            charging: false,
            level,
        });
    }
    found
}

/// The DualSense and DualSense Edge controllers Windows lists.
fn playstation() -> Vec<Controller> {
    let paths = || -> windows::core::Result<Vec<HSTRING>> {
        let mut selectors = Vec::new();
        // Sony's vendor id, with the DualSense's and the Edge's product ids;
        // the game pad collection (usage page 1, usage 5).
        for product in [0x0CE6, 0x0DF2] {
            selectors.push(format!(
                "({})",
                HidDevice::GetDeviceSelectorVidPid(0x01, 0x05, 0x054C, product)?
            ));
        }
        let found =
            DeviceInformation::FindAllAsyncAqsFilter(&HSTRING::from(selectors.join(" OR ")))?
                .join()?;
        let mut paths = Vec::new();
        for index in 0..found.Size()? {
            paths.push(found.GetAt(index)?.Id()?);
        }
        Ok(paths)
    };
    paths()
        .unwrap_or_default()
        .iter()
        .filter_map(dualsense)
        .collect()
}

/// One DualSense's battery, from its input report.
fn dualsense(path: &HSTRING) -> Option<Controller> {
    // SAFETY: A handle to a HID device, closed when dropped; the report
    // buffers are our own and as long as the report sizes Windows gave.
    unsafe {
        let handle = Owned::new(
            CreateFileW(
                path,
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
            .ok()?,
        );
        let mut data = PHIDP_PREPARSED_DATA::default();
        if !HidD_GetPreparsedData(*handle, &mut data) {
            return None;
        }
        let mut caps = HIDP_CAPS::default();
        let status = HidP_GetCaps(data, &mut caps);
        let _ = HidD_FreePreparsedData(data);
        status.ok().ok()?;
        let length = usize::from(caps.InputReportByteLength);
        let mut report = vec![0u8; length];
        // Where the status byte is: report 1 by USB, report 0x31 by
        // Bluetooth, which the controller only sends after being asked for
        // its calibration data, as games and Steam do.
        let (id, status_at, tries) = match length {
            64 => (0x01, 54, 1),
            78 => {
                let mut feature = [0u8; 41];
                feature[0] = 0x05;
                let _ = HidD_GetFeature(*handle, feature.as_mut_ptr().cast(), 41);
                (0x31, 55, 4)
            }
            _ => return None,
        };
        let mut read = false;
        for attempt in 0..tries {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(120));
            }
            report.fill(0);
            report[0] = id;
            if HidD_GetInputReport(*handle, report.as_mut_ptr().cast(), length as u32) {
                read = true;
                break;
            }
        }
        if !read {
            return None;
        }
        let (level, state) = (report[status_at] & 0x0F, report[status_at] >> 4);
        let (percent, charging) = match state {
            0 => (u8::min(level * 10 + 5, 100), false),
            1 => (u8::min(level * 10 + 5, 100), true),
            2 => (100, false),
            _ => return None,
        };
        Some(Controller {
            maker: Maker::PlayStation,
            percent: Some(percent),
            charging,
            level: None,
        })
    }
}

/// `primary`, unless it says nothing about the charge and `fallback` has
/// something.
fn better(primary: Vec<Controller>, fallback: Vec<Controller>) -> Vec<Controller> {
    if primary
        .iter()
        .any(|controller| controller.percent.is_some())
        || fallback.is_empty()
    {
        primary
    } else {
        fallback
    }
}

fn property(info: &DeviceInformation, name: &str) -> Option<IPropertyValue> {
    info.Properties()
        .ok()?
        .Lookup(&HSTRING::from(name))
        .ok()?
        .cast()
        .ok()
}

fn container(info: &DeviceInformation, name: &str) -> Option<GUID> {
    let id = property(info, name)?.GetGuid().ok()?;
    (id != GUID::zeroed()).then_some(id)
}

fn battery_percent(info: &DeviceInformation) -> Option<u8> {
    let value = property(info, BATTERY)?;
    let raw = value
        .GetUInt8()
        .ok()
        .map(i64::from)
        .or_else(|| value.GetUInt16().ok().map(i64::from))
        .or_else(|| value.GetUInt32().ok().map(i64::from))
        .or_else(|| value.GetInt32().ok().map(i64::from))?;
    (0..=100).contains(&raw).then_some(raw as u8)
}

/// The controllers that are paired and connected over Bluetooth, which is
/// where Windows' own settings page gets its percentage: split into Xbox and
/// PlayStation ones. The battery sits on the endpoint or on one of the
/// device's nodes, which share its container.
fn bluetooth() -> (Vec<Controller>, Vec<Controller>) {
    let read = || -> windows::core::Result<Vec<(Maker, Option<u8>)>> {
        let properties = |names: &[&str]| -> IIterable<HSTRING> {
            names
                .iter()
                .map(|name| HSTRING::from(*name))
                .collect::<Vec<_>>()
                .into()
        };
        let endpoints = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &HSTRING::from(AEP),
            &properties(&[AEP_CONTAINER, CONNECTED, BATTERY]),
            DeviceInformationKind::AssociationEndpoint,
        )?
        .join()?;
        let nodes = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &HSTRING::from(NODES),
            &properties(&[CONTAINER, BATTERY]),
            DeviceInformationKind::Device,
        )?
        .join()?;
        let mut node_batteries: Vec<(GUID, u8)> = Vec::new();
        for index in 0..nodes.Size()? {
            let node = nodes.GetAt(index)?;
            if let (Some(id), Some(percent)) = (container(&node, CONTAINER), battery_percent(&node))
            {
                node_batteries.push((id, percent));
            }
        }
        let mut found = Vec::new();
        for index in 0..endpoints.Size()? {
            let endpoint = endpoints.GetAt(index)?;
            let connected = property(&endpoint, CONNECTED)
                .and_then(|value| value.GetBoolean().ok())
                .unwrap_or(false);
            if !connected {
                continue;
            }
            let name = endpoint.Name()?.to_string().to_lowercase();
            let maker = if name.contains("xbox") {
                Maker::Xbox
            } else if name.contains("dualsense")
                || name.contains("dualshock")
                || name.contains("wireless controller")
            {
                Maker::PlayStation
            } else {
                continue;
            };
            let id = container(&endpoint, AEP_CONTAINER);
            let percent = battery_percent(&endpoint).or_else(|| {
                node_batteries
                    .iter()
                    .find(|(node, _)| Some(*node) == id)
                    .map(|(_, percent)| *percent)
            });
            found.push((maker, percent));
        }
        Ok(found)
    };
    let mut xbox = Vec::new();
    let mut playstation = Vec::new();
    for (maker, percent) in read().unwrap_or_default() {
        let controller = Controller {
            maker,
            percent,
            charging: false,
            level: None,
        };
        match maker {
            Maker::Xbox => xbox.push(controller),
            Maker::PlayStation => playstation.push(controller),
        }
    }
    (xbox, playstation)
}
