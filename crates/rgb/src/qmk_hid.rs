//! Raw HID access on Windows for [`crate::qmk`]: enumeration through SetupAPI and overlapped
//! reads and writes with timeouts (a keyboard that stops answering never blocks the worker).

use std::io;
use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FlushQueue, HidD_FreePreparsedData, HidD_GetAttributes,
    HidD_GetHidGuid, HidD_GetManufacturerString, HidD_GetPreparsedData, HidD_GetProductString, HidP_GetCaps,
    PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::core::{GUID, HSTRING, PCWSTR};

use crate::qmk::{HidDevice, HidLink, REPORT_LEN, Report, USAGE, USAGE_PAGE};

/// How long a write may take before it is cancelled.
const WRITE_TIMEOUT: Duration = Duration::from_millis(200);

/// A handle closed on drop.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is owned by this value and closed exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

// SAFETY: file and event handles are process-wide and may be used from any thread; each `Handle`
// is owned by exactly one value.
unsafe impl Send for Handle {}

/// A device information set destroyed on drop.
struct DevInfo(HDEVINFO);

impl Drop for DevInfo {
    fn drop(&mut self) {
        // SAFETY: the set is owned by this value and destroyed exactly once.
        let _ = unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

fn to_io(e: &windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

/// Opens a HID interface; without access rights only for querying attributes.
fn open_path(path: &str, access: u32, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<Handle> {
    // SAFETY: the path is a valid wide string for the duration of the call; the returned handle is
    // owned by `Handle`.
    let handle = unsafe {
        CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, flags, None)
    }
    .map_err(|e| to_io(&e))?;
    Ok(Handle(handle))
}

/// Usage page, usage and report lengths of an open interface.
fn caps(handle: &Handle) -> Option<HIDP_CAPS> {
    let mut data = PHIDP_PREPARSED_DATA::default();
    // SAFETY: the handle is valid; `data` receives a buffer that is freed below.
    if !unsafe { HidD_GetPreparsedData(handle.0, &raw mut data) } {
        return None;
    }
    let mut caps = HIDP_CAPS::default();
    // SAFETY: `data` is the valid preparsed data returned above.
    let status = unsafe { HidP_GetCaps(data, &raw mut caps) };
    // SAFETY: frees the buffer returned by HidD_GetPreparsedData.
    let _ = unsafe { HidD_FreePreparsedData(data) };
    (status == HIDP_STATUS_SUCCESS).then_some(caps)
}

/// A HID string (manufacturer or product), empty if the device has none.
fn hid_string(handle: &Handle, get: unsafe fn(HANDLE, *mut core::ffi::c_void, u32) -> bool) -> String {
    let mut buf = [0u16; 128];
    // SAFETY: the buffer is valid for its size in bytes; the function writes a NUL-terminated
    // string into it.
    let ok = unsafe { get(handle.0, buf.as_mut_ptr().cast(), u32::try_from(size_of_val(&buf)).unwrap_or(0)) };
    if !ok {
        return String::new();
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// The device paths of all present HID interfaces.
fn interface_paths() -> io::Result<Vec<String>> {
    // SAFETY: no arguments.
    let guid: GUID = unsafe { HidD_GetHidGuid() };
    // SAFETY: lists present device interfaces of the HID class; the set is destroyed by `DevInfo`.
    let set = unsafe {
        SetupDiGetClassDevsW(Some(&raw const guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
    }
    .map_err(|e| to_io(&e))?;
    let set = DevInfo(set);
    let mut paths = Vec::new();
    for index in 0.. {
        let mut data = SP_DEVICE_INTERFACE_DATA {
            cbSize: u32::try_from(size_of::<SP_DEVICE_INTERFACE_DATA>()).unwrap_or(0),
            ..Default::default()
        };
        // SAFETY: `data` is initialized with its size; the call fails after the last interface.
        if unsafe { SetupDiEnumDeviceInterfaces(set.0, None, &raw const guid, index, &raw mut data) }.is_err() {
            break;
        }
        let mut required = 0u32;
        // SAFETY: a size query (no buffer); it fails with ERROR_INSUFFICIENT_BUFFER by design.
        let _ =
            unsafe { SetupDiGetDeviceInterfaceDetailW(set.0, &raw const data, None, 0, Some(&raw mut required), None) };
        if required < 8 {
            continue;
        }
        // A u32 buffer keeps the detail structure aligned.
        let mut buf = vec![0u32; (required as usize).div_ceil(4)];
        let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
        // SAFETY: the buffer is at least `required` bytes and aligned for the structure; cbSize is
        // the size of the fixed part, as the API requires.
        unsafe { (*detail).cbSize = u32::try_from(size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>()).unwrap_or(0) };
        // SAFETY: as above; the API writes at most `required` bytes.
        if unsafe { SetupDiGetDeviceInterfaceDetailW(set.0, &raw const data, Some(detail), required, None, None) }
            .is_err()
        {
            continue;
        }
        // The path is a NUL-terminated UTF-16 string after the 4-byte size field.
        let words: Vec<u16> = buf.iter().flat_map(|w| [(*w & 0xFFFF) as u16, (*w >> 16) as u16]).collect();
        let path: Vec<u16> = words.iter().skip(2).take_while(|c| **c != 0).copied().collect();
        paths.push(String::from_utf16_lossy(&path));
    }
    Ok(paths)
}

/// The raw HID interfaces of QMK keyboards.
pub(crate) fn devices() -> io::Result<Vec<HidDevice>> {
    let mut out = Vec::new();
    for path in interface_paths()? {
        // Without access rights: keyboards and mice are opened exclusively by the system, but
        // their attributes can still be queried.
        let Ok(handle) = open_path(&path, 0, FILE_FLAGS_AND_ATTRIBUTES(0)) else { continue };
        let Some(caps) = caps(&handle) else { continue };
        if caps.UsagePage != USAGE_PAGE || caps.Usage != USAGE {
            continue;
        }
        let mut attributes =
            HIDD_ATTRIBUTES { Size: u32::try_from(size_of::<HIDD_ATTRIBUTES>()).unwrap_or(0), ..Default::default() };
        // SAFETY: the handle is valid and `attributes` is initialized with its size.
        if !unsafe { HidD_GetAttributes(handle.0, &raw mut attributes) } {
            continue;
        }
        out.push(HidDevice {
            path,
            vid: attributes.VendorID,
            pid: attributes.ProductID,
            manufacturer: hid_string(&handle, HidD_GetManufacturerString),
            product: hid_string(&handle, HidD_GetProductString),
        });
    }
    Ok(out)
}

/// An open raw HID interface.
struct Link {
    handle: Handle,
    event: Handle,
    input_len: usize,
    output_len: usize,
}

/// Opens the raw HID interface of a keyboard for reading and writing.
pub(crate) fn open(device: &HidDevice) -> io::Result<Box<dyn HidLink>> {
    let handle = open_path(&device.path, (GENERIC_READ | GENERIC_WRITE).0, FILE_FLAG_OVERLAPPED)?;
    let caps = caps(&handle).ok_or_else(|| io::Error::other("cannot read the HID capabilities"))?;
    // Report id byte + payload.
    let input_len = usize::from(caps.InputReportByteLength);
    let output_len = usize::from(caps.OutputReportByteLength);
    if input_len < REPORT_LEN + 1 || output_len < REPORT_LEN + 1 {
        return Err(io::Error::other(format!("unexpected report sizes {input_len}/{output_len}")));
    }
    // SAFETY: drops input reports queued before this session.
    let _ = unsafe { HidD_FlushQueue(handle.0) };
    // SAFETY: an unnamed manual-reset event without security attributes.
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(|e| to_io(&e))?;
    Ok(Box::new(Link { handle, event: Handle(event), input_len, output_len }))
}

impl Link {
    /// Runs one overlapped operation and waits at most `timeout` for it. Returns the byte count,
    /// `None` on timeout (the operation is cancelled).
    fn overlapped(
        &mut self,
        timeout: Duration,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> io::Result<Option<usize>> {
        let mut ov = OVERLAPPED { hEvent: self.event.0, ..OVERLAPPED::default() };
        // SAFETY: the event handle is valid.
        unsafe { ResetEvent(self.event.0) }.map_err(|e| to_io(&e))?;
        if let Err(e) = start(self.handle.0, &raw mut ov) {
            if e.code() != ERROR_IO_PENDING.to_hresult() {
                return Err(to_io(&e));
            }
            let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1).min(u32::MAX - 1);
            // SAFETY: the event handle is valid.
            let wait = unsafe { WaitForSingleObject(self.event.0, millis) };
            if wait != WAIT_OBJECT_0 {
                let mut n = 0u32;
                // SAFETY: `ov` belongs to the pending operation on this handle; waiting for its
                // completion keeps `ov` and the buffer valid until the cancellation took effect.
                let completed = unsafe {
                    let _ = CancelIoEx(self.handle.0, Some(&raw const ov));
                    GetOverlappedResult(self.handle.0, &raw const ov, &raw mut n, true)
                };
                // It may have completed between the timeout and the cancellation.
                return Ok(completed.is_ok().then_some(n as usize));
            }
        }
        let mut n = 0u32;
        // SAFETY: the operation has completed (synchronously or signalled); `ov` is valid.
        unsafe { GetOverlappedResult(self.handle.0, &raw const ov, &raw mut n, false) }.map_err(|e| to_io(&e))?;
        Ok(Some(n as usize))
    }
}

impl HidLink for Link {
    fn write(&mut self, report: &Report) -> io::Result<()> {
        // Report id 0, then the payload, padded to the output report length.
        let mut buf = vec![0u8; self.output_len];
        buf[1..=REPORT_LEN].copy_from_slice(report);
        let buf = &buf[..];
        // SAFETY: `buf` outlives the operation (`overlapped` returns after completion or
        // cancellation).
        match self.overlapped(WRITE_TIMEOUT, |h, ov| unsafe { WriteFile(h, Some(buf), None, Some(ov)) })? {
            Some(_) => Ok(()),
            None => Err(io::Error::new(io::ErrorKind::TimedOut, "the keyboard did not accept the report")),
        }
    }

    fn read(&mut self, timeout: Duration) -> io::Result<Option<Report>> {
        let mut buf = vec![0u8; self.input_len];
        let slice = &mut buf[..];
        // SAFETY: `slice` outlives the operation, as for writes.
        let n = self.overlapped(timeout, |h, ov| unsafe { ReadFile(h, Some(slice), None, Some(ov)) })?;
        Ok(n.filter(|n| *n > REPORT_LEN).map(|_| {
            let mut report = [0u8; REPORT_LEN];
            report.copy_from_slice(&buf[1..=REPORT_LEN]);
            report
        }))
    }
}
