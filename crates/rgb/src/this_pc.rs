//! Whether a host name or address is this PC, decided without any network traffic: no name is
//! resolved, nothing is sent and no socket is opened. Used to tell whether an OpenRGB server
//! runs on this PC (it may then also list the devices Tessera's native backends drive).

use std::net::IpAddr;

/// This PC's own names and addresses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ThisPc {
    /// Its names in lower case (the DNS host name and the NetBIOS name), without a domain.
    pub names: Vec<String>,
    /// The unicast addresses of its network interfaces.
    pub addresses: Vec<IpAddr>,
}

impl ThisPc {
    /// Asks Windows for the computer's names and the addresses of its network interfaces (local
    /// queries only; on other platforms nothing is known).
    pub(crate) fn query() -> Self {
        #[cfg(windows)]
        {
            Self { names: windows::names(), addresses: windows::addresses() }
        }
        #[cfg(not(windows))]
        {
            Self::default()
        }
    }

    /// Whether `host` (trimmed, lower case, IPv6 without brackets) is certainly this PC, without
    /// asking for its names and addresses: `localhost` or a loopback or unspecified address
    /// (`127.0.0.0/8`, `::1` in any form, `::ffff:127.0.0.1`, `0.0.0.0`, `::`).
    pub(crate) fn is_loopback(host: &str) -> bool {
        if host == "localhost" || host.ends_with(".localhost") {
            return true;
        }
        host.parse::<IpAddr>().is_ok_and(|ip| {
            let ip = ip.to_canonical();
            ip.is_loopback() || ip.is_unspecified()
        })
    }

    /// Whether `host` (trimmed, lower case, IPv6 without brackets) is this PC: a loopback
    /// address or `localhost` ([`Self::is_loopback`]), one of its own addresses, or its name,
    /// also with a domain (`mypc`, `mypc.fritz.box`).
    pub(crate) fn is(&self, host: &str) -> bool {
        if Self::is_loopback(host) {
            return true;
        }
        if let Ok(ip) = host.parse::<IpAddr>() {
            let ip = ip.to_canonical();
            return self.addresses.iter().any(|a| a.to_canonical() == ip);
        }
        let host = host.trim_end_matches('.');
        let label = host.split('.').next().unwrap_or(host);
        !label.is_empty() && self.names.iter().any(|n| !n.is_empty() && (n == host || n == label))
    }
}

#[cfg(windows)]
mod windows {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use windows::Win32::Foundation::NO_ERROR;
    use windows::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetUnicastIpAddressTable, MIB_UNICASTIPADDRESS_ROW, MIB_UNICASTIPADDRESS_TABLE,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC};
    use windows::Win32::System::SystemInformation::{
        COMPUTER_NAME_FORMAT, ComputerNameNetBIOS, ComputerNamePhysicalDnsHostname, GetComputerNameExW,
    };
    use windows::core::PWSTR;

    /// The computer's DNS host name and NetBIOS name, lower case.
    pub(super) fn names() -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for format in [ComputerNamePhysicalDnsHostname, ComputerNameNetBIOS] {
            if let Some(name) = computer_name(format).map(|n| n.trim().to_lowercase())
                && !name.is_empty()
                && !out.contains(&name)
            {
                out.push(name);
            }
        }
        out
    }

    fn computer_name(format: COMPUTER_NAME_FORMAT) -> Option<String> {
        let mut buf = [0u16; 256];
        let mut len = u32::try_from(buf.len()).unwrap_or(0);
        // SAFETY: the buffer holds `len` UTF-16 units; the call writes at most that many and
        // stores the number written (without the terminator) in `len`.
        unsafe { GetComputerNameExW(format, Some(PWSTR(buf.as_mut_ptr())), &raw mut len) }.ok()?;
        let len = usize::try_from(len).ok()?.min(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }

    /// A table returned by `GetUnicastIpAddressTable`, freed with `FreeMibTable` when dropped.
    struct Table(*mut MIB_UNICASTIPADDRESS_TABLE);

    impl Table {
        fn rows(&self) -> &[MIB_UNICASTIPADDRESS_ROW] {
            // SAFETY: the call returned a table of `NumEntries` rows laid out contiguously after
            // the header. The row pointer is derived from the table pointer without a reference
            // to the declared one-element array, so its provenance covers the whole allocation;
            // the slice cannot outlive `self`, which owns the allocation.
            unsafe {
                let count = usize::try_from((*self.0).NumEntries).unwrap_or(0);
                let first = std::ptr::addr_of!((*self.0).Table).cast::<MIB_UNICASTIPADDRESS_ROW>();
                std::slice::from_raw_parts(first, count)
            }
        }
    }

    impl Drop for Table {
        fn drop(&mut self) {
            // SAFETY: the pointer was returned by GetUnicastIpAddressTable and is freed once.
            unsafe { FreeMibTable(self.0.cast_const().cast()) };
        }
    }

    /// The unicast IPv4 and IPv6 addresses of every network interface.
    pub(super) fn addresses() -> Vec<IpAddr> {
        let mut table: *mut MIB_UNICASTIPADDRESS_TABLE = std::ptr::null_mut();
        // SAFETY: valid out pointer; on success the table is owned (and freed) by `Table`.
        let rc = unsafe { GetUnicastIpAddressTable(AF_UNSPEC, &raw mut table) };
        if rc != NO_ERROR || table.is_null() {
            tracing::debug!("cannot list this PC's addresses: {rc:?}");
            return Vec::new();
        }
        let table = Table(table);
        table
            .rows()
            .iter()
            .filter_map(|row| {
                // SAFETY: every variant of the union starts with the address family, which tells
                // which variant the row holds.
                unsafe {
                    let family = row.Address.si_family;
                    if family == AF_INET {
                        Some(IpAddr::V4(Ipv4Addr::from(u32::from_be(row.Address.Ipv4.sin_addr.S_un.S_addr))))
                    } else if family == AF_INET6 {
                        Some(IpAddr::V6(Ipv6Addr::from(row.Address.Ipv6.sin6_addr.u.Byte)))
                    } else {
                        None
                    }
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_pc_by_loopback_name_and_address() {
        let pc = ThisPc {
            names: vec!["gaming-pc".into(), "gamingpc".into()],
            addresses: vec!["192.0.2.10".parse().unwrap(), "2001:db8::10".parse().unwrap()],
        };
        for host in [
            "localhost",
            "openrgb.localhost",
            "127.0.0.1",
            "127.0.0.2",
            "::1",
            "0:0:0:0:0:0:0:1",
            "::ffff:127.0.0.1",
            "0.0.0.0",
            "192.0.2.10",
            "::ffff:192.0.2.10",
            "2001:db8::10",
            "gaming-pc",
            "gamingpc",
            "gaming-pc.fritz.box",
            "gaming-pc.",
        ] {
            assert!(pc.is(host), "{host}");
        }
        for host in ["192.0.2.11", "2001:db8::11", "nas.local", "gaming", "pc.gaming-pc", "", "."] {
            assert!(!pc.is(host), "{host}");
        }
        // Without its names and addresses only loopback counts.
        assert!(ThisPc::default().is("::1") && !ThisPc::default().is("192.0.2.10"));
        assert!(ThisPc::is_loopback("127.1.2.3") && !ThisPc::is_loopback("gaming-pc"));
    }

    /// The real query (local only): whatever it finds, loopback stays this PC and every address
    /// it lists counts as this PC.
    #[test]
    fn the_query_finds_consistent_results() {
        let pc = ThisPc::query();
        assert!(pc.is("127.0.0.1"));
        for a in &pc.addresses {
            assert!(pc.is(&a.to_string()), "{a}");
        }
        for n in &pc.names {
            assert!(pc.is(n) && n == &n.to_lowercase(), "{n}");
        }
    }
}
