//! mDNS response parser and device collector. Each input is read two ways
//! (`check`): as it is, and as the parts of a response that the target builds
//! (`built`). A short run does not find the name of a known service, so the
//! collector gets no service from the input as it is. A third read (`flags`)
//! checks the AirPlay password flag of a device, and a fourth read (`access`)
//! checks its pairing disabled flag.
//!
//! Input of the built read: the first byte, modulo 8, is the number of
//! records. Then come four fields: label A, label B, host A, host B. A field
//! is one length byte `L` and then `L % 32` bytes, or fewer at the end of the
//! input. Then come the records. A record is a shape byte and its bytes:
//!
//! - bits 0 to 2: kind. 0: PTR. 1: SRV. 2: TXT with entries. 3: A. 4: AAAA. 5: TXT with a field as
//!   its data. 6: AAAA with `fe80` as its first two bytes. 7: the type is the next 2 input bytes
//!   and the data is a field.
//! - bits 3 to 4: service, the index into `ServiceKind::ALL`.
//! - bit 5: label A or B.
//! - bit 6: host A or B.
//! - bit 7: set: TTL 0. Clear: TTL 120.
//!
//! An instance name is the label, as one DNS label, and the service name. A
//! host name is the host, as one label, and `local`. An empty label or host
//! is left out of the name. The bytes of a label and of a host are used as
//! they are.
//!
//! - PTR: the owner is the service name, the data is the instance.
//! - SRV: the owner is the instance. The data is 4 zero bytes, 2 input bytes for the port, and the
//!   host.
//! - TXT with entries: the owner is the instance. The next input byte, modulo 4, is the number of
//!   entries. An entry is a key byte and a field. The key byte, modulo the length of `TXT_KEYS`
//!   plus 1, is the index into `TXT_KEYS`. The entry is the key, `=` and the field. The last index
//!   means no key: the entry is the field alone. For the keys `model` and `rpMd`, bit 7 of the key
//!   byte puts `AppleTV`, the decimal number of one input byte and `,` before the field. Bit 7 of
//!   the byte with the number of entries puts one more entry first, because a short run does not
//!   find a field of hex digits: `features=0x` and the low 6 bits of that byte as 2 hex digits.
//!   With bit 6 too, the entry is `features=0x`, the 8 hex digits of 4 input bytes, `,0x` and the 8
//!   hex digits of 4 more input bytes.
//! - A and AAAA: the owner is the host. The data is 4 or 16 input bytes.
//! - Kinds 5 and 7: the owner is the instance.
//!
//! A record is left out only when its shape byte is missing. Each other byte
//! that is missing counts as 0. All records are answers.
#![no_main]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};

use libfuzzer_sys::fuzz_target;
use ratv_discovery::dns::RecordType;
use ratv_discovery::{Address, Collector, ServiceKind, dns};

/// TXT keys that `Device` reads in crates/ratv-discovery/src/collector.rs.
const TXT_KEYS: [&str; 12] = [
    "deviceid",
    "UniqueIdentifier",
    "rpMRtID",
    "psi",
    "model",
    "rpMd",
    "ModelName",
    "osvers",
    "features",
    "flags",
    "acl",
    "rpFl",
];

/// Same order as the collector: IPv4, other IPv6, scoped link-local, then
/// link-local without a scope id.
fn rank(a: &Address) -> u8 {
    match a.ip {
        IpAddr::V4(_) => 0,
        IpAddr::V6(ip) if !ip.is_unicast_link_local() => 1,
        IpAddr::V6(_) if a.scope_id != 0 => 2,
        IpAddr::V6(_) => 3,
    }
}

/// Takes one byte from the start of `data`. 0 when `data` is empty.
fn byte(data: &mut &[u8]) -> u8 {
    data.split_off_first().copied().unwrap_or(0)
}

/// Takes `N` bytes from the start of `data`. A byte that is missing is 0.
fn bytes<const N: usize>(data: &mut &[u8]) -> [u8; N] {
    let mut out = [0; N];
    let (head, rest) = data.split_at(N.min(data.len()));
    out[..head.len()].copy_from_slice(head);
    *data = rest;
    out
}

/// Takes one field from the start of `data`: a length byte `L`, then `L % 32`
/// bytes, or fewer at the end of `data`. Empty when `data` is empty.
fn field<'a>(data: &mut &'a [u8]) -> &'a [u8] {
    let Some((&len, rest)) = data.split_first() else {
        return &[];
    };
    let (field, rest) = rest.split_at(usize::from(len % 32).min(rest.len()));
    *data = rest;
    field
}

/// Writes `first` as one label when it is not empty, then the labels of
/// `rest`, which is split at dots, and the end of the name. `first` is at
/// most 63 bytes long.
fn write_name(out: &mut Vec<u8>, first: &[u8], rest: &str) {
    let first = (!first.is_empty()).then_some(first);
    for label in first.into_iter().chain(rest.split('.').map(str::as_bytes)) {
        out.push(label.len() as u8);
        out.extend_from_slice(label);
    }
    out.push(0);
}

/// Builds a response from `data`, see the top of the file.
fn built(data: &[u8]) -> Vec<u8> {
    let mut data = data;
    let records = byte(&mut data) % 8;
    let labels = [field(&mut data), field(&mut data)];
    let hosts = [field(&mut data), field(&mut data)];
    let mut out = Vec::with_capacity(256 + data.len());
    // The header: id 0, the flags of a response, and the counts.
    out.extend_from_slice(&[0, 0, 0x84, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    for _ in 0..records {
        let Some(&shape) = data.split_off_first() else {
            break;
        };
        let kind = shape & 7;
        let service = ServiceKind::ALL[usize::from(shape >> 3 & 3)].service_name();
        let label = labels[usize::from(shape >> 5 & 1)];
        let host = hosts[usize::from(shape >> 6 & 1)];
        let ttl: u32 = if shape & 0x80 == 0 { 120 } else { 0 };
        let ty = match kind {
            0 => RecordType::PTR,
            1 => RecordType::SRV,
            2 | 5 => RecordType::TXT,
            3 => RecordType::A,
            4 | 6 => RecordType::AAAA,
            _ => RecordType(u16::from_be_bytes(bytes(&mut data))),
        };
        match kind {
            0 => write_name(&mut out, &[], service),
            3 | 4 | 6 => write_name(&mut out, host, "local"),
            _ => write_name(&mut out, label, service),
        }
        out.extend_from_slice(&ty.0.to_be_bytes());
        // Class IN.
        out.extend_from_slice(&[0, 1]);
        out.extend_from_slice(&ttl.to_be_bytes());
        // The length of the data is set when the data is written.
        let start = out.len() + 2;
        out.extend_from_slice(&[0, 0]);
        match kind {
            0 => write_name(&mut out, label, service),
            1 => {
                out.extend_from_slice(&[0; 4]);
                out.extend_from_slice(&bytes::<2>(&mut data));
                write_name(&mut out, host, "local");
            }
            2 => {
                let entries = byte(&mut data);
                if entries & 0x80 != 0 {
                    let entry = if entries & 0x40 == 0 {
                        format!("features=0x{:02x}", entries & 0x3f)
                    } else {
                        let low = u32::from_be_bytes(bytes(&mut data));
                        let high = u32::from_be_bytes(bytes(&mut data));
                        format!("features=0x{low:08x},0x{high:08x}")
                    };
                    // The entry is at most 30 bytes long.
                    out.push(entry.len() as u8);
                    out.extend_from_slice(entry.as_bytes());
                }
                for _ in 0..entries % 4 {
                    let key = byte(&mut data);
                    let entry = out.len() + 1;
                    out.push(0);
                    if let Some(name) = TXT_KEYS.get(usize::from(key) % (TXT_KEYS.len() + 1)) {
                        out.extend_from_slice(name.as_bytes());
                        out.push(b'=');
                        if key & 0x80 != 0 && matches!(*name, "model" | "rpMd") {
                            out.extend_from_slice(b"AppleTV");
                            out.extend_from_slice(byte(&mut data).to_string().as_bytes());
                            out.push(b',');
                        }
                    }
                    out.extend_from_slice(field(&mut data));
                    // An entry is at most 48 bytes long.
                    out[entry - 1] = (out.len() - entry) as u8;
                }
            }
            3 => out.extend_from_slice(&bytes::<4>(&mut data)),
            4 => out.extend_from_slice(&bytes::<16>(&mut data)),
            6 => {
                let mut ip = bytes::<16>(&mut data);
                ip[..2].copy_from_slice(&[0xfe, 0x80]);
                out.extend_from_slice(&ip);
            }
            _ => out.extend_from_slice(field(&mut data)),
        }
        // The data is shorter than 256 bytes.
        let len = (out.len() - start) as u16;
        out[start - 2..start].copy_from_slice(&len.to_be_bytes());
        // The answer count. At most 7 records are written.
        out[7] += 1;
    }
    out
}

/// Parses `msg`, adds it to collectors from several sources and checks the
/// devices and the follow-up queries.
fn check(msg: &[u8]) {
    for record in dns::parse(msg).into_iter().flatten() {
        let _ = (&record.name, record.ty, record.ttl, &record.data);
    }
    let ll = Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 1);
    let link = |scope| Some(SocketAddr::V6(SocketAddrV6::new(ll, 5353, 0, scope)));
    let v4 = Some(SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 5353)));
    // A global address with a scope id: the source address gets scope id 0;
    // link-local AAAA addresses get scope id 3.
    let global = Some(SocketAddr::V6(SocketAddrV6::new(
        Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1),
        5353,
        0,
        3,
    )));
    // An IPv4-mapped source with a scope id: stored as IPv4, scope id 0.
    let mapped = Some(SocketAddr::V6(SocketAddrV6::new(
        Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped(),
        5353,
        0,
        3,
    )));
    // Sources that are not kept as addresses.
    let unspecified = Some(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 5353)));
    let multicast = Some(SocketAddr::V6(SocketAddrV6::new(
        Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 0xfb),
        5353,
        0,
        2,
    )));
    let broadcast = Some(SocketAddr::V6(SocketAddrV6::new(
        Ipv4Addr::BROADCAST.to_ipv6_mapped(),
        5353,
        0,
        3,
    )));
    // Adds a message once from each source in the pair. The pairs with
    // `first` and `second` add the two parts of the message from different
    // sources, so one host can have scoped and unscoped link-local
    // addresses. The first byte selects where the message is split.
    let cut = msg.first().map_or(0, |&b| usize::from(b)).min(msg.len());
    let (first, second) = msg.split_at(cut);
    'pairs: for adds in [
        [(msg, None), (msg, None)],
        [(msg, link(1)), (msg, link(2))],
        [(msg, v4), (msg, link(1))],
        [(msg, link(1)), (msg, None)],
        [(msg, mapped), (msg, v4)],
        [(first, v4), (second, link(1))],
        // A scoped link-local source, then an AAAA record for the same IP
        // from an IPv4 packet (no scope id).
        [(first, link(1)), (second, v4)],
        // A source that is not kept, then one that is.
        [(msg, unspecified), (msg, v4)],
        // A multicast source with a scope id.
        [(msg, multicast), (msg, None)],
        // An IPv4-mapped broadcast source with a scope id.
        [(msg, broadcast), (msg, v4)],
        [(msg, global), (msg, None)],
        // A link-local source without a scope id.
        [(msg, link(0)), (msg, None)],
    ] {
        let mut c = Collector::new();
        for (part, source) in adds {
            if c.add(part, source).is_err() {
                continue 'pairs;
            }
        }
        let _ = c.is_complete();
        // Each follow-up query has questions only, and each label fits.
        for q in c.follow_up_queries() {
            assert!(matches!(dns::parse(&q).as_deref(), Ok([])));
            // Each follow-up query has at least one question.
            assert!(q[4..6] != [0, 0]);
            // Same value as `MAX_QUERY_LEN` in crates/ratv-discovery/src/collector.rs.
            assert!(q.len() <= 1200);
        }
        // A complete device always has an address.
        let complete = c.complete_devices();
        assert!(complete.iter().all(|d| !d.addresses.is_empty()));
        let devices = c.devices();
        // Same value as `MAX_INSTANCES` in crates/ratv-discovery/src/collector.rs.
        assert!(devices.iter().map(|d| d.services.len()).sum::<usize>() <= 1024);
        for device in devices.iter().chain(&complete) {
            let _ = (device.name(), device.model(), device.identifier());
            let _ = (device.output_uid(), device.os_version());
            let _ = device.airplay_features();
            let _ = device.airplay_password_required();
            let _ = device.pairing_disabled();
            let _ = device.is_apple_tv();
            assert_eq!(device.identifiers().next(), device.identifier());
            let _ = device.socket_addr(ServiceKind::Companion);
            let addrs = &device.addresses;
            // Same value as `MAX_ADDRESSES` in crates/ratv-discovery/src/collector.rs.
            assert!(addrs.len() <= 16);
            for (i, a) in addrs.iter().enumerate() {
                let _ = (a.socket_addr(1), a.to_string());
                // IPv4-mapped addresses are stored as IPv4.
                assert_eq!(a.ip, a.ip.to_canonical());
                // Unspecified, multicast and broadcast addresses are left out.
                assert!(!a.ip.is_unspecified() && !a.ip.is_multicast());
                assert!(!matches!(a.ip, IpAddr::V4(v4) if v4.is_broadcast()));
                // Only link-local IPv6 addresses have a scope id.
                assert!(
                    a.scope_id == 0 || matches!(a.ip, IpAddr::V6(ip) if ip.is_unicast_link_local())
                );
                // No duplicates, and never the same IP with and without a scope id.
                for b in &addrs[i + 1..] {
                    assert!(a != b);
                    assert!(a.ip != b.ip || (a.scope_id != 0 && b.scope_id != 0));
                }
            }
            assert!(addrs.is_sorted_by_key(rank));
        }
    }
}

/// Checks `Device::airplay_password_required` with a response of two
/// records for one AirPlay instance: SRV, and TXT with the one entry `flags=`
/// and a value. A short run does not find such a response.
///
/// Input: a form byte, then 8 bytes for a number. The form byte modulo 3
/// picks what is before the value: nothing, `0x` or `0X`. The value is the
/// number in hex, in upper case with bit 6. With bit 7 the value is a field
/// as it is, and the result is not checked.
fn flags(data: &[u8]) {
    let mut data = data;
    let form = byte(&mut data);
    let number = u64::from_be_bytes(bytes(&mut data));
    let mut entry = b"flags=".to_vec();
    entry.extend_from_slice(["", "0x", "0X"][usize::from(form % 3)].as_bytes());
    let known = form & 0x80 == 0;
    if !known {
        entry.extend_from_slice(field(&mut data));
    } else if form & 0x40 == 0 {
        entry.extend_from_slice(format!("{number:x}").as_bytes());
    } else {
        entry.extend_from_slice(format!("{number:X}").as_bytes());
    }
    // Priority 0, weight 0, port 1, then the host.
    let mut srv = vec![0, 0, 0, 0, 0, 1];
    write_name(&mut srv, b"h", "local");
    // The entry is at most 39 bytes long.
    let mut txt = vec![entry.len() as u8];
    txt.extend_from_slice(&entry);
    // The header: id 0, the flags of a response, and 2 answers.
    let mut msg = vec![0, 0, 0x84, 0, 0, 0, 0, 2, 0, 0, 0, 0];
    for (ty, rdata) in [(RecordType::SRV, &srv), (RecordType::TXT, &txt)] {
        write_name(&mut msg, b"f", ServiceKind::AirPlay.service_name());
        msg.extend_from_slice(&ty.0.to_be_bytes());
        // Class IN, TTL 120.
        msg.extend_from_slice(&[0, 1, 0, 0, 0, 120]);
        // The data is shorter than 256 bytes.
        msg.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
        msg.extend_from_slice(rdata);
    }
    let mut c = Collector::new();
    c.add(&msg, None).unwrap();
    let devices = c.devices();
    assert_eq!(devices.len(), 1);
    let required = devices[0].airplay_password_required();
    if known {
        assert_eq!(required, Some(number & 0x80 != 0));
    }
}

/// Checks `Device::pairing_disabled` with a response of four records for one
/// host: SRV and TXT of an AirPlay instance, and SRV and TXT of a Companion
/// instance. Each TXT record has one entry. A short run does not find such a
/// response.
///
/// Input: a form byte, then 8 bytes for a number. Bits 0 to 1 of the form
/// byte pick the AirPlay entry: `x=`, `acl=0`, `acl=1` or `acl=2`. Bits 2 to
/// 3 pick the Companion entry: `x=`, or `rpFl=` with nothing, `0x` or `0X`
/// before the value. The value is the number in hex, in upper case with bit
/// 6. With bit 7 the value is a field as it is, and the result is not
/// checked.
fn access(data: &[u8]) {
    let mut data = data;
    let form = byte(&mut data);
    let number = u64::from_be_bytes(bytes(&mut data));
    let (acl, airplay) = [
        ("x=", None),
        ("acl=0", Some(false)),
        ("acl=1", Some(true)),
        ("acl=2", None),
    ][usize::from(form & 3)];
    let known = form & 0x80 == 0;
    let (rpfl, companion) = match form >> 2 & 3 {
        0 => (b"x=".to_vec(), None),
        prefix => {
            let mut entry = b"rpFl=".to_vec();
            entry.extend_from_slice(["", "0x", "0X"][usize::from(prefix) - 1].as_bytes());
            if !known {
                entry.extend_from_slice(field(&mut data));
            } else if form & 0x40 == 0 {
                entry.extend_from_slice(format!("{number:x}").as_bytes());
            } else {
                entry.extend_from_slice(format!("{number:X}").as_bytes());
            }
            (entry, Some(number & 0x04 != 0))
        }
    };
    // Priority 0, weight 0, port 1, then the host.
    let mut srv = vec![0, 0, 0, 0, 0, 1];
    write_name(&mut srv, b"h", "local");
    // The header: id 0, the flags of a response, and 4 answers.
    let mut msg = vec![0, 0, 0x84, 0, 0, 0, 0, 4, 0, 0, 0, 0];
    for (kind, entry) in [
        (ServiceKind::AirPlay, acl.as_bytes()),
        (ServiceKind::Companion, &rpfl[..]),
    ] {
        // The entry is at most 38 bytes long.
        let mut txt = vec![entry.len() as u8];
        txt.extend_from_slice(entry);
        for (ty, rdata) in [(RecordType::SRV, &srv), (RecordType::TXT, &txt)] {
            write_name(&mut msg, b"f", kind.service_name());
            msg.extend_from_slice(&ty.0.to_be_bytes());
            // Class IN, TTL 120.
            msg.extend_from_slice(&[0, 1, 0, 0, 0, 120]);
            // The data is shorter than 256 bytes.
            msg.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
            msg.extend_from_slice(rdata);
        }
    }
    let mut c = Collector::new();
    c.add(&msg, None).unwrap();
    let devices = c.devices();
    assert_eq!(devices.len(), 1);
    let disabled = devices[0].pairing_disabled();
    if known {
        let expected = match (airplay, companion) {
            (None, None) => None,
            (a, b) => Some(a == Some(true) || b == Some(true)),
        };
        assert_eq!(disabled, expected);
    }
}

fuzz_target!(|data: &[u8]| {
    check(data);
    check(&built(data));
    flags(data);
    access(data);
});
