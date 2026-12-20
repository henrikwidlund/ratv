//! mDNS response parser and device collector.
#![no_main]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};

use libfuzzer_sys::fuzz_target;
use ratv_discovery::{Address, Collector, ServiceKind, dns};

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

fuzz_target!(|data: &[u8]| {
    for record in dns::parse(data).into_iter().flatten() {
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
    // `first` and `second` add the two parts of the input from different
    // sources, so one host can have scoped and unscoped link-local
    // addresses. The first byte selects where the input is split.
    let cut = data.first().map_or(0, |&b| usize::from(b)).min(data.len());
    let (first, second) = data.split_at(cut);
    'pairs: for adds in [
        [(data, None), (data, None)],
        [(data, link(1)), (data, link(2))],
        [(data, v4), (data, link(1))],
        [(data, link(1)), (data, None)],
        [(data, mapped), (data, v4)],
        [(first, v4), (second, link(1))],
        // A scoped link-local source, then an AAAA record for the same IP
        // from an IPv4 packet (no scope id).
        [(first, link(1)), (second, v4)],
        // A source that is not kept, then one that is.
        [(data, unspecified), (data, v4)],
        // A multicast source with a scope id.
        [(data, multicast), (data, None)],
        // An IPv4-mapped broadcast source with a scope id.
        [(data, broadcast), (data, v4)],
        [(data, global), (data, None)],
        // A link-local source without a scope id.
        [(data, link(0)), (data, None)],
    ] {
        let mut c = Collector::new();
        for (msg, source) in adds {
            if c.add(msg, source).is_err() {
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
        assert!(c.complete_devices().iter().all(|d| !d.addresses.is_empty()));
        let devices = c.devices();
        // Same value as `MAX_INSTANCES` in crates/ratv-discovery/src/collector.rs.
        assert!(devices.iter().map(|d| d.services.len()).sum::<usize>() <= 1024);
        for device in devices.iter().chain(&c.complete_devices()) {
            let _ = (device.name(), device.model(), device.identifier());
            let _ = (device.output_uid(), device.os_version());
            let _ = device.airplay_features();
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
});
