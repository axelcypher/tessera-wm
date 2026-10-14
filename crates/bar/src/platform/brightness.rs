//! The brightness source: the brightness of the built-in display, read and set with WMI
//! (`root\WMI`: `WmiMonitorBrightness.CurrentBrightness` and
//! `WmiMonitorBrightnessMethods.WmiSetBrightness`), the interface laptop panels implement.
//!
//! External monitors are not controlled through WMI (they would need DDC/CI); without a
//! built-in panel the query returns nothing and the widget stays hidden. The WMI connection is
//! opened once on the poller thread (which is in the multithreaded COM apartment) and opened
//! again after an error.

use std::time::Duration;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoSetProxyBlanket, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_BSTR, VT_I4, VT_UI1, VariantClear};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_GENERIC_FLAG_TYPE, WbemLocator,
};
use windows::core::{BSTR, PCWSTR, w};

use super::poller::{Probe, Reading};
use crate::sources::SourceUpdate;

/// `RPC_C_AUTHN_WINNT` and `RPC_C_AUTHZ_NONE` (from `rpcdce.h`).
const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;
/// How long a query waits for the next object (milliseconds).
const NEXT_TIMEOUT_MS: i32 = 5_000;
/// Retry interval while there is no built-in display or WMI fails.
const RETRY: Duration = Duration::from_secs(60);

/// A VARIANT, cleared when dropped.
struct Variant(VARIANT);

impl Variant {
    fn empty() -> Self {
        Self(VARIANT::default())
    }

    fn with(vt: VARENUM, set: impl FnOnce(&mut windows::Win32::System::Variant::VARIANT_0_0_0)) -> Self {
        let mut v = VARIANT::default();
        // SAFETY: the VARIANT is zeroed (VT_EMPTY); the type tag and the matching member of the
        // value union are written together.
        unsafe {
            let inner = &mut *v.Anonymous.Anonymous;
            inner.vt = vt;
            set(&mut inner.Anonymous);
        }
        Self(v)
    }

    fn vt(&self) -> VARENUM {
        // SAFETY: the tag is valid in every VARIANT.
        unsafe { self.0.Anonymous.Anonymous.vt }
    }

    /// An integer value (`uint8` and `uint32` properties arrive as `VT_UI1` and `VT_I4`).
    fn integer(&self) -> Option<i64> {
        // SAFETY: the member read matches the type tag.
        unsafe {
            match self.vt() {
                VT_UI1 => Some(i64::from(self.0.Anonymous.Anonymous.Anonymous.bVal)),
                VT_I4 => Some(i64::from(self.0.Anonymous.Anonymous.Anonymous.lVal)),
                _ => None,
            }
        }
    }

    fn string(&self) -> Option<BSTR> {
        // SAFETY: the member read matches the type tag; the BSTR is cloned, the VARIANT keeps
        // (and later frees) its own.
        (self.vt() == VT_BSTR).then(|| unsafe { (*self.0.Anonymous.Anonymous.Anonymous.bstrVal).clone() })
    }
}

impl Drop for Variant {
    fn drop(&mut self) {
        // SAFETY: a VARIANT initialised by us or by WMI; cleared exactly once.
        let _ = unsafe { VariantClear(&raw mut self.0) };
    }
}

/// A WMI connection to `root\WMI`.
struct Wmi {
    services: IWbemServices,
}

impl Wmi {
    fn connect() -> windows::core::Result<Self> {
        // SAFETY: COM is initialised on this thread (poller threads join the MTA).
        let locator: IWbemLocator = unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)? };
        let empty = BSTR::new();
        // SAFETY: valid BSTR arguments; no context.
        let services =
            unsafe { locator.ConnectServer(&BSTR::from("ROOT\\WMI"), &empty, &empty, &empty, 0, &empty, None)? };
        // SAFETY: sets the authentication of the proxy we own; WMI needs impersonation.
        unsafe {
            CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
        }
        Ok(Self { services })
    }

    /// The first object of a WQL query (the built-in display); `None` without one.
    fn first(&self, query: &str) -> windows::core::Result<Option<IWbemClassObject>> {
        // SAFETY: valid BSTR arguments; no context.
        let objects: IEnumWbemClassObject = unsafe {
            self.services.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(query),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?
        };
        let mut row = [None];
        let mut returned = 0u32;
        // SAFETY: one slot for one object and a valid out pointer.
        unsafe { objects.Next(NEXT_TIMEOUT_MS, &mut row, &raw mut returned) }.ok()?;
        let [object] = row;
        Ok(object.filter(|_| returned == 1))
    }

    fn property(object: &IWbemClassObject, name: PCWSTR) -> windows::core::Result<Variant> {
        let mut value = Variant::empty();
        // SAFETY: valid property name and out pointer; the VARIANT is cleared by `Variant`.
        unsafe { object.Get(name, 0, &raw mut value.0, None, None)? };
        Ok(value)
    }

    fn brightness(&self) -> windows::core::Result<Option<u8>> {
        let Some(display) = self.first("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")? else {
            return Ok(None);
        };
        let value = Self::property(&display, w!("CurrentBrightness"))?;
        Ok(value.integer().and_then(|v| u8::try_from(v.clamp(0, 100)).ok()))
    }

    fn set_brightness(&self, percent: u8) -> windows::core::Result<()> {
        let Some(methods) = self.first("SELECT __PATH FROM WmiMonitorBrightnessMethods WHERE Active=TRUE")? else {
            return Ok(());
        };
        let Some(path) = Self::property(&methods, w!("__PATH"))?.string() else { return Ok(()) };
        let mut class: Option<IWbemClassObject> = None;
        // SAFETY: valid class name and out pointer; no context.
        unsafe {
            self.services.GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&raw mut class),
                None,
            )?;
        }
        let Some(class) = class else { return Ok(()) };
        let mut signature: Option<IWbemClassObject> = None;
        // SAFETY: valid method name and out pointer; the output signature is not needed.
        unsafe { class.GetMethod(w!("WmiSetBrightness"), 0, &raw mut signature, std::ptr::null_mut())? };
        let Some(signature) = signature else { return Ok(()) };
        // SAFETY: plain COM call.
        let params = unsafe { signature.SpawnInstance(0)? };
        let timeout = Variant::with(VT_I4, |v| v.lVal = 0);
        let level = Variant::with(VT_UI1, |v| v.bVal = percent.min(100));
        // SAFETY: valid property names and initialised VARIANTs (type 0: the declared type).
        unsafe {
            params.Put(w!("Timeout"), 0, &raw const timeout.0, 0)?;
            params.Put(w!("Brightness"), 0, &raw const level.0, 0)?;
            self.services.ExecMethod(
                &path,
                &BSTR::from("WmiSetBrightness"),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                &params,
                None,
                None,
            )?;
        }
        Ok(())
    }
}

/// Reads and sets the brightness of the built-in display.
pub(crate) struct BrightnessProbe {
    wmi: Option<Wmi>,
}

impl BrightnessProbe {
    pub(crate) fn new() -> Self {
        Self { wmi: None }
    }

    fn wmi(&mut self) -> Option<&Wmi> {
        if self.wmi.is_none() {
            match Wmi::connect() {
                Ok(wmi) => self.wmi = Some(wmi),
                Err(e) => tracing::debug!("cannot connect to WMI: {e}"),
            }
        }
        self.wmi.as_ref()
    }
}

impl Probe for BrightnessProbe {
    fn read(&mut self, interval: Duration) -> Reading {
        let Some(wmi) = self.wmi() else { return Reading::new(Some(SourceUpdate::Brightness(None)), RETRY) };
        match wmi.brightness() {
            Ok(Some(percent)) => Reading::new(Some(SourceUpdate::Brightness(Some(percent))), interval),
            // No built-in display (a desktop, or the lid is closed).
            Ok(None) => Reading::new(Some(SourceUpdate::Brightness(None)), interval.max(RETRY)),
            Err(e) => {
                tracing::debug!("cannot read the brightness: {e}");
                self.wmi = None;
                Reading::new(Some(SourceUpdate::Brightness(None)), interval.max(RETRY))
            }
        }
    }

    fn set_level(&mut self, percent: u8) {
        let Some(wmi) = self.wmi() else { return };
        if let Err(e) = wmi.set_brightness(percent) {
            tracing::warn!("cannot set the brightness: {e}");
            self.wmi = None;
        }
    }
}
