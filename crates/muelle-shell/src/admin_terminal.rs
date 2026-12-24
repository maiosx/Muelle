//! Runs a typed command in a new, elevated PowerShell window.

use windows::{
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::{
            Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// `data` as standard base64, which PowerShell's `-EncodedCommand` reads
/// (of UTF-16LE text), so that no quoting of the command can go wrong.
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let value = (u32::from(bytes[0]) << 16) | (u32::from(bytes[1]) << 8) | u32::from(bytes[2]);
        for position in 0..4 {
            if position <= chunk.len() {
                text.push(ALPHABET[((value >> (18 - 6 * position)) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// The arguments that make PowerShell run `command` and stay open.
#[must_use]
pub fn arguments(command: &str) -> String {
    let units: Vec<u8> = command.encode_utf16().flat_map(u16::to_le_bytes).collect();
    format!("-NoLogo -NoExit -EncodedCommand {}", base64(&units))
}

/// Opens PowerShell as administrator (Windows asks for consent) in the
/// user's profile folder, where PowerShell starts for a normal window, and
/// runs `command` in it. Blocks while the consent prompt is up: call it from
/// a thread of its own.
pub fn run_as_administrator(command: &str) -> windows::core::Result<()> {
    let arguments = HSTRING::from(arguments(command));
    let directory = std::env::var_os("USERPROFILE")
        .filter(|folder| std::path::Path::new(folder).is_dir())
        .map(|folder| HSTRING::from(folder.as_os_str()));
    // SAFETY: COM is initialised and released on this thread, around the call.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: w!("powershell.exe"),
        lpParameters: PCWSTR(arguments.as_ptr()),
        lpDirectory: directory
            .as_ref()
            .map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: The strings live for the duration of the call.
    let result = unsafe { ShellExecuteExW(&mut request) };
    if initialized {
        // SAFETY: Balances the successful initialisation above.
        unsafe { CoUninitialize() };
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_pads_like_the_standard_alphabet() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn command_is_sent_as_utf16() {
        assert_eq!(arguments("a"), "-NoLogo -NoExit -EncodedCommand YQA=");
    }
}
