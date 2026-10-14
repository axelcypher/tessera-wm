//! Monitor enumeration shared by the daemon, the bar and the FX service, so that every process
//! identifies monitors the same way.
//!
//! Monitor ids have the form `DEL4310-5&1a6c0954&0&UID209155` (model and device instance, the
//! same format komorebi uses in `display_index_preferences`). They are stable across reboots and
//! do not depend on the enumeration order.

use tessera_core::MonitorInfo;

/// Derives the monitor id from a device interface path such as
/// `\\?\DISPLAY#DEL4310#5&1a6c0954&0&UID209155#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}`.
#[must_use]
pub fn id_from_device_path(path: &str) -> Option<String> {
    let mut parts = path.split('#');
    let first = parts.next()?;
    if !first.to_ascii_uppercase().ends_with("DISPLAY") {
        return None;
    }
    let model = parts.next().filter(|s| !s.is_empty())?;
    let instance = parts.next().filter(|s| !s.is_empty())?;
    Some(format!("{model}-{instance}"))
}

/// Registry key (below `HKLM\SYSTEM\CurrentControlSet\Enum\DISPLAY`) of a monitor id.
#[must_use]
pub fn registry_key_of(id: &str) -> Option<String> {
    let (model, instance) = id.split_once('-')?;
    Some(format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{model}\{instance}\Device Parameters"))
}

/// Extracts the serial number from an EDID block: the text of a "display product serial number"
/// descriptor (tag 0xFF), else the numeric serial of the header.
#[must_use]
pub fn edid_serial(edid: &[u8]) -> Option<String> {
    if edid.len() < 128 || edid[..8] != [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00] {
        return None;
    }
    for start in [54usize, 72, 90, 108] {
        let d = &edid[start..start + 18];
        if d[0] == 0 && d[1] == 0 && d[2] == 0 && d[3] == 0xFF {
            let text: String = d[5..18]
                .iter()
                .take_while(|b| **b != 0x0A && **b != 0x00)
                .map(|b| char::from(*b))
                .collect::<String>()
                .trim()
                .to_owned();
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    let numeric = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);
    (numeric != 0).then(|| numeric.to_string())
}

/// All active monitors.
#[must_use]
pub fn monitors() -> Vec<MonitorInfo> {
    imp::monitors()
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;

    use tessera_core::{MonitorInfo, Rect};
    use windows::Win32::Devices::Display::{
        DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_MODE_INFO,
        DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME,
        DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
    };
    use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
        MONITORINFOEXW,
    };
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_BINARY, RegGetValueW};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::WindowsAndMessaging::{EDD_GET_DEVICE_INTERFACE_NAME, MONITORINFOF_PRIMARY};
    use windows::core::{BOOL, HSTRING, PCWSTR};

    fn wide_to_string(buf: &[u16]) -> String {
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len])
    }

    fn rect(r: RECT) -> Rect {
        Rect::from_ltrb(r.left, r.top, r.right, r.bottom)
    }

    /// GDI device name (`\\.\DISPLAY1`) → (friendly name, device path) via the DisplayConfig API.
    fn display_config_names() -> HashMap<String, (String, String)> {
        let mut out = HashMap::new();
        let (mut np, mut nm) = (0u32, 0u32);
        // SAFETY: valid out pointers.
        if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &raw mut np, &raw mut nm) } != ERROR_SUCCESS {
            return out;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        // SAFETY: the buffers hold `np`/`nm` elements as reported above.
        let rc = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &raw mut np,
                paths.as_mut_ptr(),
                &raw mut nm,
                modes.as_mut_ptr(),
                None,
            )
        };
        if rc != ERROR_SUCCESS {
            return out;
        }
        for p in paths.iter().take(np as usize) {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            source.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            source.header.size = u32::try_from(std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>()).unwrap_or(0);
            source.header.adapterId = p.sourceInfo.adapterId;
            source.header.id = p.sourceInfo.id;
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            target.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            target.header.size = u32::try_from(std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>()).unwrap_or(0);
            target.header.adapterId = p.targetInfo.adapterId;
            target.header.id = p.targetInfo.id;
            // SAFETY: both packets are correctly sized and typed.
            let ok = unsafe {
                DisplayConfigGetDeviceInfo(&raw mut source.header) == 0
                    && DisplayConfigGetDeviceInfo(&raw mut target.header) == 0
            };
            if ok {
                out.insert(
                    wide_to_string(&source.viewGdiDeviceName),
                    (wide_to_string(&target.monitorFriendlyDeviceName), wide_to_string(&target.monitorDevicePath)),
                );
            }
        }
        out
    }

    fn interface_path(gdi_name: &[u16]) -> Option<String> {
        let mut dd = DISPLAY_DEVICEW {
            cb: u32::try_from(std::mem::size_of::<DISPLAY_DEVICEW>()).unwrap_or(0),
            ..Default::default()
        };
        // SAFETY: `gdi_name` is NUL terminated (from MONITORINFOEXW); `dd` is correctly sized.
        let ok =
            unsafe { EnumDisplayDevicesW(PCWSTR(gdi_name.as_ptr()), 0, &raw mut dd, EDD_GET_DEVICE_INTERFACE_NAME) };
        ok.as_bool().then(|| wide_to_string(&dd.DeviceID))
    }

    fn serial_of(id: &str) -> String {
        let Some(key) = super::registry_key_of(id) else { return String::new() };
        let mut buf = vec![0u8; 512];
        let mut size = u32::try_from(buf.len()).unwrap_or(512);
        // SAFETY: `buf` provides `size` writable bytes; the strings outlive the call.
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                &HSTRING::from(key),
                &HSTRING::from("EDID"),
                RRF_RT_REG_BINARY,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        if rc != ERROR_SUCCESS {
            return String::new();
        }
        buf.truncate(size as usize);
        super::edid_serial(&buf).unwrap_or_default()
    }

    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `&mut Vec<HMONITOR>` passed to EnumDisplayMonitors below.
        let list = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        list.push(monitor);
        true.into()
    }

    pub(super) fn monitors() -> Vec<MonitorInfo> {
        let mut handles: Vec<HMONITOR> = Vec::new();
        // SAFETY: the callback only pushes into `handles`, which outlives the call.
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut handles as isize)) };
        let names = display_config_names();
        let mut out = Vec::with_capacity(handles.len());
        for h in handles {
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = u32::try_from(std::mem::size_of::<MONITORINFOEXW>()).unwrap_or(0);
            // SAFETY: MONITORINFOEXW starts with MONITORINFO and cbSize announces the larger size.
            if !unsafe { GetMonitorInfoW(h, (&raw mut info).cast::<MONITORINFO>()) }.as_bool() {
                continue;
            }
            let gdi_name = wide_to_string(&info.szDevice);
            let (friendly, config_path) = names.get(&gdi_name).cloned().unwrap_or_default();
            let path =
                if config_path.is_empty() { interface_path(&info.szDevice).unwrap_or_default() } else { config_path };
            let id = super::id_from_device_path(&path).unwrap_or_else(|| gdi_name.clone());
            let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
            // SAFETY: valid out pointers.
            let _ = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &raw mut dpi_x, &raw mut dpi_y) };
            out.push(MonitorInfo {
                serial: serial_of(&id),
                id,
                name: if friendly.is_empty() { gdi_name } else { friendly },
                rect: rect(info.monitorInfo.rcMonitor),
                work_area: rect(info.monitorInfo.rcWork),
                dpi: dpi_x.max(1),
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        out
    }
}

#[cfg(not(windows))]
mod imp {
    use tessera_core::MonitorInfo;

    pub(super) fn monitors() -> Vec<MonitorInfo> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_paths() {
        let path = r"\\?\DISPLAY#DEL4310#5&1a6c0954&0&UID209155#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(id_from_device_path(path).as_deref(), Some("DEL4310-5&1a6c0954&0&UID209155"));
        assert_eq!(id_from_device_path(r"\\.\DISPLAY1"), None);
        assert_eq!(id_from_device_path(""), None);
        assert_eq!(
            registry_key_of("DEL4310-5&1a6c0954&0&UID209155").as_deref(),
            Some(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\DEL4310\5&1a6c0954&0&UID209155\Device Parameters")
        );
    }

    #[cfg(windows)]
    #[test]
    fn monitors_are_enumerated() {
        for m in monitors() {
            assert!(!m.id.is_empty());
            assert!(m.dpi > 0);
            assert!(m.rect.width > 0 && m.rect.height > 0, "{m:?}");
            assert_eq!(
                m.rect.intersection(&m.work_area),
                Some(m.work_area),
                "the work area lies inside the monitor: {m:?}"
            );
        }
    }

    #[test]
    fn edid_serials() {
        let mut edid = vec![0u8; 128];
        edid[..8].copy_from_slice(&[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]);
        edid[12..16].copy_from_slice(&1234u32.to_le_bytes());
        assert_eq!(edid_serial(&edid).as_deref(), Some("1234"));
        edid[72..77].copy_from_slice(&[0, 0, 0, 0xFF, 0]);
        edid[77..90].copy_from_slice(b"ABC123\n      ");
        assert_eq!(edid_serial(&edid).as_deref(), Some("ABC123"));
        assert_eq!(edid_serial(&edid[..100]), None);
        assert_eq!(edid_serial(&[0u8; 128]), None);
    }
}
