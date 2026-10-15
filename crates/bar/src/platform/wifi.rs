//! The Wi-Fi source: the connection of the first wireless adapter, read with the Native Wifi
//! API (`wlanapi.dll`).
//!
//! On Windows 11 24H2 and newer the network name (and the signal of the connection) is only
//! told to apps that have location access; without it `WlanQueryInterface` fails with
//! `ERROR_ACCESS_DENIED` and the widget shows the connection without a name (see
//! `docs/bar.md`).

use std::time::Duration;

use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::{
    WLAN_API_VERSION_2_0, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE,
    WLAN_RADIO_STATE, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle, WlanQueryInterface,
    dot11_radio_state_on, wlan_interface_state_connected, wlan_intf_opcode_current_connection,
    wlan_intf_opcode_radio_state,
};

use super::poller::{Probe, Reading};
use crate::metrics::{self, WifiInfo, WifiState};
use crate::sources::SourceUpdate;

/// Retry interval while the WLAN service is not available.
const REOPEN: Duration = Duration::from_secs(60);

/// A WLAN client handle, closed when dropped.
struct Client(HANDLE);

impl Client {
    fn open() -> Option<Self> {
        let (mut version, mut handle) = (0u32, HANDLE::default());
        // SAFETY: valid out pointers; the handle is owned (and closed) by `Client`.
        let rc = unsafe { WlanOpenHandle(WLAN_API_VERSION_2_0, None, &raw mut version, &raw mut handle) };
        if rc != ERROR_SUCCESS.0 {
            // ERROR_SERVICE_NOT_ACTIVE: no WLAN AutoConfig service (no wireless adapter).
            tracing::debug!("WlanOpenHandle failed: {rc}");
            return None;
        }
        Some(Self(handle))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by WlanOpenHandle and is closed exactly once.
        unsafe { WlanCloseHandle(self.0, None) };
    }
}

/// Memory returned by the WLAN API, freed with `WlanFreeMemory` when dropped.
struct WlanMemory<T>(*mut T);

impl<T> WlanMemory<T> {
    /// The value, borrowed from the allocation.
    fn get(&self) -> &T {
        // SAFETY: the pointer was returned non-null by the WLAN API for a `T` and stays valid
        // until `drop`; the reference cannot outlive `self`.
        unsafe { &*self.0 }
    }
}

impl<T> Drop for WlanMemory<T> {
    fn drop(&mut self) {
        // SAFETY: allocated by the WLAN API and freed exactly once.
        unsafe { WlanFreeMemory(self.0.cast_const().cast()) };
    }
}

/// Reads the Wi-Fi state.
pub(crate) struct WifiProbe {
    client: Option<Client>,
}

impl WifiProbe {
    pub(crate) fn new() -> Self {
        Self { client: Client::open() }
    }

    /// The wireless interfaces; `Err` with the error code when the client handle failed (the
    /// WLAN AutoConfig service was restarted, e.g. by a driver update).
    fn interfaces(client: &Client) -> Result<Vec<WLAN_INTERFACE_INFO>, u32> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: valid client handle and out pointer; the list is freed by `WlanMemory`.
        let rc = unsafe { WlanEnumInterfaces(client.0, None, &raw mut list) };
        if rc != ERROR_SUCCESS.0 {
            tracing::debug!("WlanEnumInterfaces failed: {rc}");
            return Err(rc);
        }
        if list.is_null() {
            return Ok(Vec::new());
        }
        let list = WlanMemory(list);
        let count = usize::try_from(list.get().dwNumberOfItems).unwrap_or(0);
        // SAFETY: the list holds `dwNumberOfItems` entries laid out contiguously from the
        // declared one-element array; the pointer is derived from the allocation without a
        // reference to that array, and the entries are copied before the list is freed.
        Ok(unsafe {
            let first = std::ptr::addr_of!((*list.0).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>();
            std::slice::from_raw_parts(first, count).to_vec()
        })
    }

    /// Queries a fixed-size value of an interface.
    fn query<T: Copy>(client: &Client, interface: &WLAN_INTERFACE_INFO, opcode: WLAN_INTF_OPCODE) -> Option<T> {
        let mut size = 0u32;
        let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
        // SAFETY: valid client handle, interface GUID and out pointers; the data is freed by
        // `WlanMemory` and only read when it is at least as large as `T`.
        let rc = unsafe {
            WlanQueryInterface(
                client.0,
                &raw const interface.InterfaceGuid,
                opcode,
                None,
                &raw mut size,
                &raw mut data,
                None,
            )
        };
        if rc != ERROR_SUCCESS.0 || data.is_null() {
            // ERROR_ACCESS_DENIED: no location access (Windows 11 24H2); ERROR_INVALID_STATE:
            // not connected.
            tracing::trace!(?opcode, "WlanQueryInterface failed: {rc}");
            return None;
        }
        let data = WlanMemory(data.cast::<T>());
        (usize::try_from(size).unwrap_or(0) >= std::mem::size_of::<T>()).then(|| *data.get())
    }

    /// The reading of the first wireless adapter (`None` without one); `Err` when the client
    /// handle failed and must be opened again.
    fn reading(client: &Client) -> Result<Option<WifiInfo>, u32> {
        let interfaces = Self::interfaces(client)?;
        // The connected adapter if there is one, else the first.
        let Some(interface) =
            interfaces.iter().find(|i| i.isState == wlan_interface_state_connected).or(interfaces.first())
        else {
            return Ok(None);
        };
        let connected = interface.isState == wlan_interface_state_connected;
        let radios: Vec<(bool, bool)> =
            Self::query::<WLAN_RADIO_STATE>(client, interface, wlan_intf_opcode_radio_state)
                .map(|r| {
                    let n = usize::try_from(r.dwNumberOfPhys).unwrap_or(0).min(r.PhyRadioState.len());
                    r.PhyRadioState[..n]
                        .iter()
                        .map(|p| {
                            (
                                p.dot11SoftwareRadioState == dot11_radio_state_on,
                                p.dot11HardwareRadioState == dot11_radio_state_on,
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
        let state = metrics::wifi_state(connected, &radios);
        let (ssid, signal) = if state == WifiState::Connected {
            match Self::query::<WLAN_CONNECTION_ATTRIBUTES>(client, interface, wlan_intf_opcode_current_connection) {
                Some(c) => {
                    let assoc = c.wlanAssociationAttributes;
                    let len =
                        usize::try_from(assoc.dot11Ssid.uSSIDLength).unwrap_or(0).min(assoc.dot11Ssid.ucSSID.len());
                    let signal = u8::try_from(assoc.wlanSignalQuality.min(100)).ok();
                    (metrics::ssid_text(&assoc.dot11Ssid.ucSSID[..len]), signal)
                }
                None => (None, None),
            }
        } else {
            (None, None)
        };
        Ok(Some(WifiInfo { state, ssid, signal }))
    }
}

impl Probe for WifiProbe {
    fn read(&mut self, interval: Duration) -> Reading {
        if self.client.is_none() {
            self.client = Client::open();
        }
        let Some(client) = &self.client else {
            return Reading::new(Some(SourceUpdate::Wifi(None)), interval.max(REOPEN));
        };
        match Self::reading(client) {
            Ok(info) => Reading::new(Some(SourceUpdate::Wifi(info)), interval),
            Err(_) => {
                // The handle is no longer usable (V2-N14): it is closed, and the next reading
                // opens a new one; the widget hides until then.
                self.client = None;
                Reading::new(Some(SourceUpdate::Wifi(None)), interval)
            }
        }
    }
}
