//! The Bluetooth source: the state of the Bluetooth radio (`Windows.Devices.Radios`) and the
//! connected devices, Classic and Low Energy (`Windows.Devices.Enumeration` with the
//! `BluetoothDevice` / `BluetoothLEDevice` connection status selectors).
//!
//! The WinRT operations are asynchronous; the poller thread waits for each with a timeout and
//! cancels it when it takes too long.

use std::time::Duration;

use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::Foundation::ERROR_TIMEOUT;
use windows_core::{HSTRING, RuntimeType};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

use super::poller::{Probe, Reading};
use crate::metrics::BluetoothInfo;
use crate::sources::SourceUpdate;

/// Longest wait for one WinRT operation.
const OP_TIMEOUT: Duration = Duration::from_secs(5);

/// Waits for a WinRT operation for at most `timeout`; cancels it on timeout. The result is
/// fetched on this thread (only a completion signal crosses threads, so the result type need
/// not be `Send`).
fn wait<T: RuntimeType + 'static>(op: &IAsyncOperation<T>, timeout: Duration) -> windows::core::Result<T> {
    let (tx, rx) = crossbeam_channel::bounded::<()>(1);
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        let _ = tx.try_send(());
        Ok(())
    }))?;
    if rx.recv_timeout(timeout).is_err() {
        let _ = op.Cancel();
        return Err(windows::core::Error::from_hresult(ERROR_TIMEOUT.to_hresult()));
    }
    op.GetResults()
}

/// Reads the Bluetooth state.
pub(crate) struct BluetoothProbe;

impl BluetoothProbe {
    /// Whether a Bluetooth radio exists (`None`: no radio) and is on.
    fn radio_on() -> windows::core::Result<Option<bool>> {
        let radios = wait(&Radio::GetRadiosAsync()?, OP_TIMEOUT)?;
        let mut found = None;
        for i in 0..radios.Size()? {
            let radio = radios.GetAt(i)?;
            if radio.Kind()? == RadioKind::Bluetooth {
                let on = radio.State()? == RadioState::On;
                found = Some(found.unwrap_or(false) || on);
            }
        }
        Ok(found)
    }

    /// The names of the devices found by an AQS selector.
    fn names(selector: &HSTRING) -> windows::core::Result<Vec<String>> {
        let devices = wait(&DeviceInformation::FindAllAsyncAqsFilter(selector)?, OP_TIMEOUT)?;
        let mut names = Vec::new();
        for i in 0..devices.Size()? {
            names.push(devices.GetAt(i)?.Name()?.to_string_lossy());
        }
        Ok(names)
    }

    fn reading() -> windows::core::Result<Option<BluetoothInfo>> {
        let Some(on) = Self::radio_on()? else { return Ok(None) };
        let mut names = Vec::new();
        if on {
            let classic = BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?;
            let le = BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected)?;
            for selector in [classic, le] {
                match Self::names(&selector) {
                    Ok(found) => names.extend(found),
                    Err(e) => tracing::debug!("cannot list the connected Bluetooth devices: {e}"),
                }
            }
        }
        Ok(Some(BluetoothInfo::new(on, names)))
    }
}

impl Probe for BluetoothProbe {
    fn read(&mut self, interval: Duration) -> Reading {
        match Self::reading() {
            Ok(info) => Reading::new(Some(SourceUpdate::Bluetooth(info)), interval),
            Err(e) => {
                tracing::debug!("cannot read the Bluetooth state: {e}");
                Reading::new(Some(SourceUpdate::Bluetooth(None)), interval)
            }
        }
    }
}
