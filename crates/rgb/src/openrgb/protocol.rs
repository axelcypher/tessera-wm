//! The OpenRGB SDK network protocol, client side.
//!
//! Every packet starts with a 16 byte little-endian header: the magic `"ORGB"`, the device
//! (controller) index, the packet id and the size of the body that follows. Strings are a
//! `u16` length that *includes* the terminating NUL, followed by the bytes and the NUL.
//!
//! The client announces protocol version [`CLIENT_PROTOCOL_VERSION`] and uses
//! `min(3, server version)`. Servers speaking protocol 0 never answer the version request;
//! the caller times out and falls back to 0. Fields added by later versions:
//!
//! | version | change relevant to this client                                   |
//! |---------|------------------------------------------------------------------|
//! | 1       | controller `vendor` string; `REQUEST_CONTROLLER_DATA` has a body  |
//! | 2       | profile packets (not used)                                       |
//! | 3       | mode `brightness_min`, `brightness_max` and `brightness`          |
//!
//! Decoding is defensive: every read is bounds checked, element counts are checked against
//! the remaining bytes *before* anything is allocated and packets larger than
//! [`MAX_PACKET_SIZE`] are refused, so a malformed or hostile server produces an error, never
//! a panic or a huge allocation.

use crate::color::Rgb;

/// `"ORGB"`.
pub(crate) const MAGIC: [u8; 4] = *b"ORGB";
/// Size of the packet header.
pub(crate) const HEADER_LEN: usize = 16;
/// Protocol version announced by this client.
pub(crate) const CLIENT_PROTOCOL_VERSION: u32 = 3;
/// Name announced with `SET_CLIENT_NAME`.
pub(crate) const CLIENT_NAME: &str = "Tessera";
/// Largest packet body accepted from a server.
pub(crate) const MAX_PACKET_SIZE: u32 = 8 * 1024 * 1024;
/// Largest controller count accepted from a server.
pub(crate) const MAX_CONTROLLERS: u32 = 1024;
/// Largest zone matrix accepted (cells).
const MAX_MATRIX_CELLS: u64 = 1 << 18;

/// Packet ids.
pub(crate) mod packet {
    /// Client → server, no body; reply: `u32` count.
    pub(crate) const REQUEST_CONTROLLER_COUNT: u32 = 0;
    /// Client → server, body `u32` protocol version (none for protocol 0); reply: controller data.
    pub(crate) const REQUEST_CONTROLLER_DATA: u32 = 1;
    /// Client → server, body `u32` client version; reply: `u32` server version.
    pub(crate) const REQUEST_PROTOCOL_VERSION: u32 = 40;
    /// Client → server, body: NUL-terminated name.
    pub(crate) const SET_CLIENT_NAME: u32 = 50;
    /// Server → client notification, no body: the controller list changed.
    pub(crate) const DEVICE_LIST_UPDATED: u32 = 100;
    /// Client → server: `u32 data_size`, `u16 count`, `count × [r, g, b, 0]`.
    pub(crate) const RGBCONTROLLER_UPDATELEDS: u32 = 1050;
    /// Client → server: `u32 data_size`, `u32 zone`, `u16 count`, `count × [r, g, b, 0]`.
    pub(crate) const RGBCONTROLLER_UPDATEZONELEDS: u32 = 1051;
    /// Client → server, no body: switch to the "Direct" (or custom) mode.
    pub(crate) const RGBCONTROLLER_SETCUSTOMMODE: u32 = 1100;
}

/// A decoding error. The messages end up in the device status.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum ProtocolError {
    #[error("bad packet magic {0:02x?} (is this really an OpenRGB SDK server?)")]
    Magic([u8; 4]),
    #[error("packet of {0} bytes exceeds the limit of {MAX_PACKET_SIZE} bytes")]
    TooLarge(u32),
    #[error("reply of {0} bytes is too short")]
    ShortReply(usize),
    #[error("server reports {0} controllers, more than the supported {MAX_CONTROLLERS}")]
    TooManyControllers(u32),
    #[error("controller data declares {declared} bytes but the packet holds {actual}")]
    DataSize { declared: u32, actual: usize },
    #[error("controller data is truncated (while reading the {0})")]
    Truncated(&'static str),
    #[error("controller data declares {count} {what}, more than the packet can hold")]
    Count { what: &'static str, count: u64 },
    #[error("zone matrix of {width}x{height} cells is too large")]
    Matrix { width: u32, height: u32 },
}

/// A packet header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Header {
    pub dev_idx: u32,
    pub id: u32,
    pub size: u32,
}

impl Header {
    /// Decodes and validates a header.
    pub(crate) fn decode(b: &[u8; HEADER_LEN]) -> Result<Self, ProtocolError> {
        let magic = [b[0], b[1], b[2], b[3]];
        if magic != MAGIC {
            return Err(ProtocolError::Magic(magic));
        }
        let word = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let header = Self { dev_idx: word(4), id: word(8), size: word(12) };
        if header.size > MAX_PACKET_SIZE {
            return Err(ProtocolError::TooLarge(header.size));
        }
        Ok(header)
    }

    /// Appends the encoded header to `out`.
    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&self.dev_idx.to_le_bytes());
        out.extend_from_slice(&self.id.to_le_bytes());
        out.extend_from_slice(&self.size.to_le_bytes());
    }
}

/// Replaces `out` with a packet consisting of a header and `body`.
fn packet(out: &mut Vec<u8>, dev_idx: u32, id: u32, body: &[u8]) {
    out.clear();
    // Bodies built here are tiny; the conversion cannot fail.
    let size = u32::try_from(body.len()).unwrap_or(u32::MAX);
    Header { dev_idx, id, size }.encode(out);
    out.extend_from_slice(body);
}

/// `REQUEST_PROTOCOL_VERSION` announcing [`CLIENT_PROTOCOL_VERSION`].
pub(crate) fn request_protocol_version(out: &mut Vec<u8>) {
    packet(out, 0, packet::REQUEST_PROTOCOL_VERSION, &CLIENT_PROTOCOL_VERSION.to_le_bytes());
}

/// `SET_CLIENT_NAME` with [`CLIENT_NAME`].
pub(crate) fn set_client_name(out: &mut Vec<u8>) {
    let mut body = Vec::with_capacity(CLIENT_NAME.len() + 1);
    body.extend_from_slice(CLIENT_NAME.as_bytes());
    body.push(0);
    packet(out, 0, packet::SET_CLIENT_NAME, &body);
}

/// `REQUEST_CONTROLLER_COUNT`.
pub(crate) fn request_controller_count(out: &mut Vec<u8>) {
    packet(out, 0, packet::REQUEST_CONTROLLER_COUNT, &[]);
}

/// `REQUEST_CONTROLLER_DATA` for controller `index`. Protocol 0 servers expect no body.
pub(crate) fn request_controller_data(out: &mut Vec<u8>, index: u32, version: u32) {
    let body = version.to_le_bytes();
    packet(out, index, packet::REQUEST_CONTROLLER_DATA, if version == 0 { &[] } else { &body });
}

/// `RGBCONTROLLER_SETCUSTOMMODE` for controller `index`.
pub(crate) fn set_custom_mode(out: &mut Vec<u8>, index: u32) {
    packet(out, index, packet::RGBCONTROLLER_SETCUSTOMMODE, &[]);
}

/// `RGBCONTROLLER_UPDATELEDS` for controller `index`: the colours of all its LEDs. At most
/// `u16::MAX` colours are sent (the protocol limit; controllers never report more).
pub(crate) fn update_leds(out: &mut Vec<u8>, index: u32, colors: &[Rgb]) {
    color_packet(out, index, packet::RGBCONTROLLER_UPDATELEDS, None, colors);
}

/// `RGBCONTROLLER_UPDATEZONELEDS` for zone `zone` of controller `index`: the colours of the
/// zone's LEDs, leaving the rest of the controller untouched.
pub(crate) fn update_zone_leds(out: &mut Vec<u8>, index: u32, zone: u32, colors: &[Rgb]) {
    color_packet(out, index, packet::RGBCONTROLLER_UPDATEZONELEDS, Some(zone), colors);
}

/// `u32 data_size` (the whole body, itself included), the optional `u32 zone`, `u16 count`,
/// then `count × [r, g, b, 0]` (an OpenRGB `RGBColor` is `0x00BBGGRR`, little endian).
fn color_packet(out: &mut Vec<u8>, index: u32, id: u32, zone: Option<u32>, colors: &[Rgb]) {
    let colors = &colors[..colors.len().min(usize::from(u16::MAX))];
    let zone_len = if zone.is_some() { 4 } else { 0 };
    // At most 4 + 4 + 2 + 4 * 65535 bytes: always fits in a u32.
    let data_size = (4 + zone_len + 2 + 4 * colors.len()) as u32;
    out.clear();
    out.reserve(HEADER_LEN + data_size as usize);
    Header { dev_idx: index, id, size: data_size }.encode(out);
    out.extend_from_slice(&data_size.to_le_bytes());
    if let Some(zone) = zone {
        out.extend_from_slice(&zone.to_le_bytes());
    }
    out.extend_from_slice(&(colors.len() as u16).to_le_bytes());
    for c in colors {
        out.extend_from_slice(&[c[0], c[1], c[2], 0]);
    }
}

/// Reads the `u32` of a version or count reply.
pub(crate) fn parse_u32(body: &[u8]) -> Result<u32, ProtocolError> {
    match body {
        [a, b, c, d, ..] => Ok(u32::from_le_bytes([*a, *b, *c, *d])),
        _ => Err(ProtocolError::ShortReply(body.len())),
    }
}

/// Reads a `REQUEST_CONTROLLER_COUNT` reply.
pub(crate) fn parse_controller_count(body: &[u8]) -> Result<u32, ProtocolError> {
    let count = parse_u32(body)?;
    if count > MAX_CONTROLLERS {
        return Err(ProtocolError::TooManyControllers(count));
    }
    Ok(count)
}

/// The parts of a controller description this client uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ControllerData {
    pub name: String,
    pub vendor: String,
    pub serial: String,
    pub location: String,
    pub modes: Vec<String>,
    pub active_mode: i32,
    pub zones: Vec<ZoneData>,
    pub num_leds: u16,
    pub num_colors: u16,
}

/// One zone of a controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ZoneData {
    pub name: String,
    pub leds_count: u32,
    pub matrix: Option<MatrixData>,
}

/// A zone matrix: `height × width` cells, row-major, holding zone-relative LED indices or
/// `0xFFFFFFFF` for "no LED".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MatrixData {
    pub height: u32,
    pub width: u32,
    pub map: Vec<u32>,
}

/// Bounds-checked little-endian reader.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    fn bytes(&mut self, n: usize, what: &'static str) -> Result<&'a [u8], ProtocolError> {
        if n > self.remaining() {
            return Err(ProtocolError::Truncated(what));
        }
        let out = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn u16(&mut self, what: &'static str) -> Result<u16, ProtocolError> {
        let b = self.bytes(2, what)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self, what: &'static str) -> Result<u32, ProtocolError> {
        let b = self.bytes(4, what)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i32(&mut self, what: &'static str) -> Result<i32, ProtocolError> {
        let b = self.bytes(4, what)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A `u16` length (including the NUL) followed by the bytes. Everything from the first NUL
    /// on is dropped; invalid UTF-8 is replaced.
    fn string(&mut self, what: &'static str) -> Result<String, ProtocolError> {
        let len = usize::from(self.u16(what)?);
        let raw = self.bytes(len, what)?;
        let text = raw.split(|&b| b == 0).next().unwrap_or_default();
        Ok(String::from_utf8_lossy(text).into_owned())
    }

    fn skip_string(&mut self, what: &'static str) -> Result<(), ProtocolError> {
        let len = usize::from(self.u16(what)?);
        self.bytes(len, what).map(drop)
    }

    /// Checks that `count` elements of at least `min_size` bytes each can fit in the rest of
    /// the data, so a hostile count cannot trigger a large allocation.
    fn count(&self, count: u64, min_size: u64, what: &'static str) -> Result<usize, ProtocolError> {
        if count.saturating_mul(min_size) > self.remaining() as u64 {
            return Err(ProtocolError::Count { what, count });
        }
        usize::try_from(count).map_err(|_| ProtocolError::Count { what, count })
    }
}

/// Smallest encoded mode: name length, ten `u32`/`i32` fields (thirteen since protocol 3),
/// colour count.
const fn mode_min_size(version: u32) -> u64 {
    if version >= 3 { 2 + 13 * 4 + 2 } else { 2 + 10 * 4 + 2 }
}
/// Name length, type, leds min/max/count, matrix length.
const ZONE_MIN_SIZE: u64 = 2 + 4 * 4 + 2;
/// Name length and value.
const LED_MIN_SIZE: u64 = 2 + 4;

/// Decodes a `REQUEST_CONTROLLER_DATA` reply encoded with protocol `version`.
pub(crate) fn parse_controller_data(body: &[u8], version: u32) -> Result<ControllerData, ProtocolError> {
    let declared = Reader { data: body, pos: 0 }.u32("data size")?;
    let end = usize::try_from(declared).unwrap_or(usize::MAX);
    if end > body.len() || end < 4 {
        return Err(ProtocolError::DataSize { declared, actual: body.len() });
    }
    let mut r = Reader { data: &body[..end], pos: 4 };
    let _device_type = r.i32("device type")?;
    let name = r.string("name")?;
    let vendor = if version >= 1 { r.string("vendor")? } else { String::new() };
    r.skip_string("description")?;
    r.skip_string("version")?;
    let serial = r.string("serial")?;
    let location = r.string("location")?;

    let num_modes = r.u16("mode count")?;
    let active_mode = r.i32("active mode")?;
    let n = r.count(num_modes.into(), mode_min_size(version), "modes")?;
    let mut modes = Vec::with_capacity(n);
    for _ in 0..n {
        modes.push(parse_mode(&mut r, version)?);
    }

    let num_zones = r.u16("zone count")?;
    let n = r.count(num_zones.into(), ZONE_MIN_SIZE, "zones")?;
    let mut zones = Vec::with_capacity(n);
    for _ in 0..n {
        zones.push(parse_zone(&mut r)?);
    }

    let num_leds = r.u16("LED count")?;
    let n = r.count(num_leds.into(), LED_MIN_SIZE, "LEDs")?;
    for _ in 0..n {
        r.skip_string("LED name")?;
        r.u32("LED value")?;
    }

    let num_colors = r.u16("colour count")?;
    let n = r.count(num_colors.into(), 4, "colours")?;
    r.bytes(n * 4, "colours")?;

    Ok(ControllerData { name, vendor, serial, location, modes, active_mode, zones, num_leds, num_colors })
}

fn parse_mode(r: &mut Reader<'_>, version: u32) -> Result<String, ProtocolError> {
    let name = r.string("mode name")?;
    let _value = r.i32("mode value")?;
    let _flags = r.u32("mode flags")?;
    let _speed_min = r.u32("mode speed range")?;
    let _speed_max = r.u32("mode speed range")?;
    if version >= 3 {
        let _brightness_min = r.u32("mode brightness range")?;
        let _brightness_max = r.u32("mode brightness range")?;
    }
    let _colors_min = r.u32("mode colour range")?;
    let _colors_max = r.u32("mode colour range")?;
    let _speed = r.u32("mode speed")?;
    if version >= 3 {
        let _brightness = r.u32("mode brightness")?;
    }
    let _direction = r.u32("mode direction")?;
    let _color_mode = r.u32("mode colour mode")?;
    let count = r.u16("mode colour count")?;
    let n = r.count(count.into(), 4, "mode colours")?;
    r.bytes(n * 4, "mode colours")?;
    Ok(name)
}

fn parse_zone(r: &mut Reader<'_>) -> Result<ZoneData, ProtocolError> {
    let name = r.string("zone name")?;
    let _zone_type = r.i32("zone type")?;
    let _leds_min = r.u32("zone LED range")?;
    let _leds_max = r.u32("zone LED range")?;
    let leds_count = r.u32("zone LED count")?;
    // Like OpenRGB's own client, the length only signals whether a matrix follows; its size
    // comes from height × width.
    let matrix_len = r.u16("zone matrix length")?;
    let matrix = if matrix_len > 0 {
        let height = r.u32("zone matrix height")?;
        let width = r.u32("zone matrix width")?;
        let cells = u64::from(height) * u64::from(width);
        if cells > MAX_MATRIX_CELLS {
            return Err(ProtocolError::Matrix { width, height });
        }
        let n = r.count(cells, 4, "zone matrix cells")?;
        let raw = r.bytes(n * 4, "zone matrix cells")?;
        let map = raw.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        Some(MatrixData { height, width, map })
    } else {
        None
    };
    Ok(ZoneData { name, leds_count, matrix })
}

/// Encoders for the server side of the protocol, used by the unit tests and the mock server.
#[cfg(test)]
pub(crate) mod testing {
    /// A zone of a [`TestController`].
    #[derive(Debug, Clone)]
    pub(crate) struct TestZone {
        pub name: String,
        pub leds: u32,
        /// `(height, width, map)`.
        pub matrix: Option<(u32, u32, Vec<u32>)>,
    }

    /// A controller as served by the mock server.
    #[derive(Debug, Clone)]
    pub(crate) struct TestController {
        pub name: String,
        pub vendor: String,
        pub serial: String,
        pub location: String,
        pub modes: Vec<String>,
        pub zones: Vec<TestZone>,
    }

    impl TestController {
        /// A controller with linear zones `(name, leds)` and the modes "Direct" and "Static".
        pub(crate) fn new(name: &str, zones: &[(&str, u32)]) -> Self {
            Self {
                name: name.into(),
                vendor: "Acme".into(),
                serial: format!("SN-{name}"),
                location: format!("HID: /dev/{name}"),
                modes: vec!["Direct".into(), "Static".into()],
                zones: zones
                    .iter()
                    .map(|(n, leds)| TestZone { name: (*n).into(), leds: *leds, matrix: None })
                    .collect(),
            }
        }

        pub(crate) fn led_count(&self) -> u32 {
            self.zones.iter().map(|z| z.leds).sum()
        }

        /// Encodes the controller description like `RGBController::GetDeviceDescription`.
        pub(crate) fn encode(&self, version: u32) -> Vec<u8> {
            fn string(out: &mut Vec<u8>, s: &str) {
                out.extend_from_slice(&(s.len() as u16 + 1).to_le_bytes());
                out.extend_from_slice(s.as_bytes());
                out.push(0);
            }
            let u32le = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
            let mut b = vec![0; 4];
            b.extend_from_slice(&6i32.to_le_bytes()); // DEVICE_TYPE_LEDSTRIP
            string(&mut b, &self.name);
            if version >= 1 {
                string(&mut b, &self.vendor);
            }
            string(&mut b, "test device");
            string(&mut b, "1.0");
            string(&mut b, &self.serial);
            string(&mut b, &self.location);
            b.extend_from_slice(&(self.modes.len() as u16).to_le_bytes());
            b.extend_from_slice(&0i32.to_le_bytes());
            for (i, mode) in self.modes.iter().enumerate() {
                string(&mut b, mode);
                b.extend_from_slice(&(i as i32).to_le_bytes());
                u32le(&mut b, 0x20); // flags
                u32le(&mut b, 1); // speed min
                u32le(&mut b, 10); // speed max
                if version >= 3 {
                    u32le(&mut b, 0);
                    u32le(&mut b, 100);
                }
                u32le(&mut b, 1); // colors min
                u32le(&mut b, 1); // colors max
                u32le(&mut b, 5); // speed
                if version >= 3 {
                    u32le(&mut b, 100);
                }
                u32le(&mut b, 0); // direction
                u32le(&mut b, 1); // color mode
                b.extend_from_slice(&1u16.to_le_bytes());
                u32le(&mut b, 0x00ff_00ff);
            }
            b.extend_from_slice(&(self.zones.len() as u16).to_le_bytes());
            for z in &self.zones {
                string(&mut b, &z.name);
                b.extend_from_slice(&(if z.matrix.is_some() { 2i32 } else { 1i32 }).to_le_bytes());
                u32le(&mut b, 0);
                u32le(&mut b, z.leds.max(1) * 2);
                u32le(&mut b, z.leds);
                match &z.matrix {
                    Some((h, w, map)) => {
                        b.extend_from_slice(&((8 + 4 * map.len()) as u16).to_le_bytes());
                        u32le(&mut b, *h);
                        u32le(&mut b, *w);
                        for v in map {
                            u32le(&mut b, *v);
                        }
                    }
                    None => b.extend_from_slice(&0u16.to_le_bytes()),
                }
            }
            let leds = self.led_count();
            b.extend_from_slice(&(leds as u16).to_le_bytes());
            for i in 0..leds {
                string(&mut b, &format!("LED {i}"));
                u32le(&mut b, i);
            }
            b.extend_from_slice(&(leds as u16).to_le_bytes());
            for _ in 0..leds {
                u32le(&mut b, 0);
            }
            let size = b.len() as u32;
            b[..4].copy_from_slice(&size.to_le_bytes());
            b
        }
    }

    /// A complete packet (header and body).
    pub(crate) fn packet(dev_idx: u32, id: u32, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        super::packet(&mut out, dev_idx, id, body);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::TestController;
    use super::*;

    fn header_of(bytes: &[u8]) -> Header {
        Header::decode(bytes[..HEADER_LEN].try_into().unwrap()).unwrap()
    }

    #[test]
    fn header_round_trip_and_validation() {
        let mut out = Vec::new();
        Header { dev_idx: 7, id: 1050, size: 42 }.encode(&mut out);
        assert_eq!(out, b"ORGB\x07\0\0\0\x1a\x04\0\0\x2a\0\0\0");
        assert_eq!(header_of(&out), Header { dev_idx: 7, id: 1050, size: 42 });

        let mut bad = out.clone();
        bad[0] = b'X';
        assert_eq!(Header::decode(bad[..16].try_into().unwrap()), Err(ProtocolError::Magic(*b"XRGB")));
        let mut huge = Vec::new();
        Header { dev_idx: 0, id: 1, size: MAX_PACKET_SIZE + 1 }.encode(&mut huge);
        assert_eq!(Header::decode(huge[..16].try_into().unwrap()), Err(ProtocolError::TooLarge(MAX_PACKET_SIZE + 1)));
    }

    #[test]
    fn request_encodings() {
        let mut out = Vec::new();
        request_protocol_version(&mut out);
        assert_eq!(out, b"ORGB\0\0\0\0\x28\0\0\0\x04\0\0\0\x03\0\0\0");
        set_client_name(&mut out);
        assert_eq!(out, b"ORGB\0\0\0\0\x32\0\0\0\x08\0\0\0Tessera\0");
        request_controller_count(&mut out);
        assert_eq!(out, b"ORGB\0\0\0\0\0\0\0\0\0\0\0\0");
        request_controller_data(&mut out, 2, 3);
        assert_eq!(out, b"ORGB\x02\0\0\0\x01\0\0\0\x04\0\0\0\x03\0\0\0");
        request_controller_data(&mut out, 2, 0);
        assert_eq!(out, b"ORGB\x02\0\0\0\x01\0\0\0\0\0\0\0");
        set_custom_mode(&mut out, 1);
        assert_eq!(out, b"ORGB\x01\0\0\0\x4c\x04\0\0\0\0\0\0");
    }

    #[test]
    fn update_leds_encoding() {
        let mut out = Vec::new();
        update_leds(&mut out, 3, &[[1, 2, 3], [250, 251, 252]]);
        let h = header_of(&out);
        assert_eq!(h, Header { dev_idx: 3, id: packet::RGBCONTROLLER_UPDATELEDS, size: 14 });
        assert_eq!(&out[16..], &[14, 0, 0, 0, 2, 0, 1, 2, 3, 0, 250, 251, 252, 0]);
        // The colour count is a u16; longer buffers are cut at the protocol limit.
        update_leds(&mut out, 0, &vec![[9, 9, 9]; 70_000]);
        assert_eq!(&out[20..22], &u16::MAX.to_le_bytes());
        assert_eq!(out.len(), 16 + 6 + 4 * usize::from(u16::MAX));
    }

    #[test]
    fn update_zone_leds_encoding() {
        let mut out = Vec::new();
        update_zone_leds(&mut out, 2, 5, &[[1, 2, 3]]);
        let h = header_of(&out);
        assert_eq!(h, Header { dev_idx: 2, id: packet::RGBCONTROLLER_UPDATEZONELEDS, size: 14 });
        assert_eq!(&out[16..], &[14, 0, 0, 0, 5, 0, 0, 0, 1, 0, 1, 2, 3, 0]);
        update_zone_leds(&mut out, 0, 0, &[]);
        assert_eq!(&out[16..], &[10, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn replies() {
        assert_eq!(parse_u32(&[3, 0, 0, 0]), Ok(3));
        assert_eq!(parse_u32(&[3, 0]), Err(ProtocolError::ShortReply(2)));
        assert_eq!(parse_controller_count(&5u32.to_le_bytes()), Ok(5));
        assert_eq!(parse_controller_count(&u32::MAX.to_le_bytes()), Err(ProtocolError::TooManyControllers(u32::MAX)));
    }

    fn sample_controller() -> TestController {
        let mut c = TestController::new("Keyboard K1", &[("Keys", 5), ("Logo", 1)]);
        c.zones[0].matrix = Some((2, 3, vec![0, 1, 2, 3, u32::MAX, 4]));
        c.modes = vec!["Direct".into(), "Static".into(), "Breathing".into()];
        c
    }

    #[test]
    fn parses_hand_built_blobs_for_every_version() {
        let c = sample_controller();
        for version in 0..=3 {
            let data = parse_controller_data(&c.encode(version), version).unwrap();
            assert_eq!(data.name, "Keyboard K1");
            assert_eq!(data.vendor, if version >= 1 { "Acme" } else { "" });
            assert_eq!(data.serial, "SN-Keyboard K1");
            assert_eq!(data.location, "HID: /dev/Keyboard K1");
            assert_eq!(data.modes, ["Direct", "Static", "Breathing"]);
            assert_eq!(data.active_mode, 0);
            assert_eq!(data.num_leds, 6);
            assert_eq!(data.num_colors, 6);
            assert_eq!(data.zones.len(), 2);
            assert_eq!(data.zones[0].name, "Keys");
            assert_eq!(data.zones[0].leds_count, 5);
            assert_eq!(
                data.zones[0].matrix,
                Some(MatrixData { height: 2, width: 3, map: vec![0, 1, 2, 3, u32::MAX, 4] })
            );
            assert_eq!(data.zones[1].name, "Logo");
            assert_eq!(data.zones[1].matrix, None);
        }
    }

    #[test]
    fn hand_built_v0_and_v3_bytes() {
        // A minimal controller written out byte by byte: no modes, one linear zone with two
        // LEDs. Protocol 3 differs from protocol 0 only by the vendor string here.
        fn blob(version: u32) -> Vec<u8> {
            let mut b: Vec<u8> = vec![0, 0, 0, 0]; // data size, patched below
            b.extend_from_slice(&[6, 0, 0, 0]); // type
            b.extend_from_slice(&[3, 0, b'A', b'B', 0]); // name "AB"
            if version >= 1 {
                b.extend_from_slice(&[2, 0, b'V', 0]); // vendor "V"
            }
            b.extend_from_slice(&[1, 0, 0]); // description ""
            b.extend_from_slice(&[1, 0, 0]); // version ""
            b.extend_from_slice(&[2, 0, b'S', 0]); // serial "S"
            b.extend_from_slice(&[2, 0, b'L', 0]); // location "L"
            b.extend_from_slice(&[0, 0, 0, 0, 0, 0]); // 0 modes, active mode 0
            b.extend_from_slice(&[1, 0]); // 1 zone
            b.extend_from_slice(&[2, 0, b'Z', 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 0, 0]);
            b.extend_from_slice(&[2, 0]); // 2 LEDs
            b.extend_from_slice(&[2, 0, b'a', 0, 0, 0, 0, 0, 2, 0, b'b', 0, 1, 0, 0, 0]);
            b.extend_from_slice(&[2, 0, 1, 2, 3, 0, 4, 5, 6, 0]); // 2 colours
            let size = b.len() as u32;
            b[..4].copy_from_slice(&size.to_le_bytes());
            b
        }
        let v0 = parse_controller_data(&blob(0), 0).unwrap();
        let v3 = parse_controller_data(&blob(3), 3).unwrap();
        assert_eq!(v3.vendor, "V");
        assert_eq!(ControllerData { vendor: "V".into(), ..v0.clone() }, v3);
        assert_eq!((v0.name.as_str(), v0.serial.as_str(), v0.location.as_str()), ("AB", "S", "L"));
        assert_eq!(v0.zones, [ZoneData { name: "Z".into(), leds_count: 2, matrix: None }]);
        assert_eq!((v0.num_leds, v0.num_colors), (2, 2));
        // The same bytes are inconsistent under the other version.
        assert!(parse_controller_data(&blob(0), 3).is_err());
    }

    #[test]
    fn every_truncation_is_an_error() {
        let c = sample_controller();
        for version in [0, 3] {
            let full = c.encode(version);
            for cut in 0..full.len() {
                let mut part = full[..cut].to_vec();
                // As declared: the data size no longer matches.
                assert!(parse_controller_data(&part, version).is_err(), "cut {cut}");
                // Consistently truncated: the parser runs out of bytes somewhere inside.
                if cut >= 4 {
                    part[..4].copy_from_slice(&(cut as u32).to_le_bytes());
                    assert!(parse_controller_data(&part, version).is_err(), "cut {cut}");
                }
            }
        }
    }

    #[test]
    fn garbage_never_panics() {
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..2000 {
            let len = (next() % 300) as usize;
            let mut data: Vec<u8> = (0..len).map(|_| next() as u8).collect();
            if len >= 4 && next() % 2 == 0 {
                data[..4].copy_from_slice(&(len as u32).to_le_bytes());
            }
            let _ = parse_controller_data(&data, (next() % 4) as u32);
        }
        // Valid prefix followed by random bytes.
        let full = sample_controller().encode(3);
        for _ in 0..500 {
            let mut data = full.clone();
            let i = 4 + (next() as usize % (full.len() - 4));
            data[i] = next() as u8;
            let _ = parse_controller_data(&data, 3);
        }
    }

    #[test]
    fn oversized_counts_are_rejected_before_allocating() {
        // 65535 modes declared in a tiny packet.
        let c = TestController::new("X", &[]);
        let mut b = c.encode(0);
        let string = |s: &str| 2 + s.len() + 1;
        let modes_at =
            4 + 4 + string("X") + string("test device") + string("1.0") + string(&c.serial) + string(&c.location);
        assert_eq!(&b[modes_at..modes_at + 2], &[2, 0]);
        b[modes_at..modes_at + 2].copy_from_slice(&u16::MAX.to_le_bytes());
        assert_eq!(parse_controller_data(&b, 0), Err(ProtocolError::Count { what: "modes", count: 65535 }));

        // 65535 LEDs and colours declared without the data.
        let mut c = TestController::new("X", &[]);
        c.modes.clear();
        let mut b = c.encode(3);
        let n = b.len();
        b[n - 4..n - 2].copy_from_slice(&u16::MAX.to_le_bytes());
        assert_eq!(parse_controller_data(&b, 3), Err(ProtocolError::Count { what: "LEDs", count: 65535 }));

        // A huge matrix.
        let mut c = TestController::new("M", &[("Z", 1)]);
        c.modes.clear();
        c.zones[0].matrix = Some((100_000, 100_000, vec![0]));
        let b = c.encode(3);
        assert_eq!(parse_controller_data(&b, 3), Err(ProtocolError::Matrix { width: 100_000, height: 100_000 }));
        // A matrix that claims more cells than the packet holds.
        c.zones[0].matrix = Some((100, 100, vec![0]));
        let b = c.encode(3);
        assert_eq!(
            parse_controller_data(&b, 3),
            Err(ProtocolError::Count { what: "zone matrix cells", count: 10_000 })
        );

        // A data size larger than the packet.
        let mut b = TestController::new("X", &[("Z", 1)]).encode(3);
        let real = b.len();
        b[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse_controller_data(&b, 3), Err(ProtocolError::DataSize { declared: u32::MAX, actual: real }));
    }

    #[test]
    fn strings_stop_at_the_first_nul_and_tolerate_bad_utf8() {
        let mut r = Reader { data: &[5, 0, b'a', 0xff, 0, b'z', 0], pos: 0 };
        assert_eq!(r.string("s").unwrap(), "a\u{fffd}");
        assert_eq!(r.remaining(), 0);
        // A zero length (no NUL at all) is an empty string.
        let mut r = Reader { data: &[0, 0], pos: 0 };
        assert_eq!(r.string("s").unwrap(), "");
        let mut r = Reader { data: &[9, 0, b'a'], pos: 0 };
        assert_eq!(r.string("name"), Err(ProtocolError::Truncated("name")));
    }
}
