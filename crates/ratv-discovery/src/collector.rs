use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fmt;
use std::net::{IpAddr, SocketAddr, SocketAddrV6};

use crate::dns::{self, RData, RecordType};
use crate::txt::{Txt, parse_features, parse_flags};

/// Service types used by Apple TV.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ServiceKind {
    /// Companion protocol (`_companion-link._tcp`).
    Companion,
    /// AirPlay 2 (`_airplay._tcp`). MRP runs inside it on tvOS 15+.
    AirPlay,
    /// MRP over plain TCP (`_mediaremotetv._tcp`), tvOS 14 and older.
    MediaRemote,
    /// AirPlay 1 audio (`_raop._tcp`).
    Raop,
}

impl ServiceKind {
    /// All known kinds.
    pub const ALL: [Self; 4] = [
        Self::Companion,
        Self::AirPlay,
        Self::MediaRemote,
        Self::Raop,
    ];

    /// mDNS service name, for example `_airplay._tcp.local`.
    #[must_use]
    pub const fn service_name(self) -> &'static str {
        match self {
            Self::Companion => "_companion-link._tcp.local",
            Self::AirPlay => "_airplay._tcp.local",
            Self::MediaRemote => "_mediaremotetv._tcp.local",
            Self::Raop => "_raop._tcp.local",
        }
    }

    /// Splits an instance name into the kind and the instance label.
    /// None if the label is empty.
    fn split(instance: &str) -> Option<(Self, &str)> {
        Self::ALL.into_iter().find_map(|kind| {
            let suffix = kind.service_name();
            let cut = instance
                .len()
                .checked_sub(suffix.len() + 1)
                .filter(|&cut| cut > 0)?;
            // None when `cut` is inside a multi-byte char: the name cannot match.
            let (label, rest) = instance.split_at_checked(cut)?;
            (rest.as_bytes()[0] == b'.' && rest[1..].eq_ignore_ascii_case(suffix))
                .then_some((kind, label))
        })
    }
}

/// A service on a device.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Service {
    /// Kind.
    pub kind: ServiceKind,
    /// Instance label, for example `Living Room`.
    pub name: String,
    /// TCP port.
    pub port: u16,
    /// TXT properties.
    pub txt: Txt,
}

/// An IP address of a device and its IPv6 scope id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Address {
    /// IP address. The collector stores an IPv4-mapped IPv6 address
    /// (`::ffff:a.b.c.d`) as IPv4.
    pub ip: IpAddr,
    /// IPv6 scope id (interface index) of the link where the address was
    /// received, or 0 if not known. Only link-local IPv6 addresses
    /// (`fe80::/10`) have one; the collector sets it to 0 for all other
    /// addresses.
    pub scope_id: u32,
}

impl Address {
    /// Sets `scope_id` only for a link-local IPv6 address.
    const fn scoped(ip: IpAddr, scope_id: u32) -> Self {
        let scope_id = match ip {
            IpAddr::V6(v6) if v6.is_unicast_link_local() => scope_id,
            _ => 0,
        };
        Self { ip, scope_id }
    }

    /// Socket address with `port`. An IPv6 address keeps the scope id.
    #[must_use]
    pub const fn socket_addr(self, port: u16) -> SocketAddr {
        match self.ip {
            IpAddr::V6(ip) => SocketAddr::V6(SocketAddrV6::new(ip, port, 0, self.scope_id)),
            ip @ IpAddr::V4(_) => SocketAddr::new(ip, port),
        }
    }
}

impl From<IpAddr> for Address {
    fn from(ip: IpAddr) -> Self {
        Self { ip, scope_id: 0 }
    }
}

/// Shows the IP, with `%scope_id` when the scope id is not 0.
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.scope_id {
            0 => self.ip.fmt(f),
            scope => write!(f, "{}%{scope}", self.ip),
        }
    }
}

/// A discovered device.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Device {
    /// Host name, ASCII letters in lower case, for example `living-room.local`.
    pub host: String,
    /// Addresses; IPv4 first, then other IPv6, then link-local IPv6 with a
    /// scope id, then link-local IPv6 without one. A link-local IPv6 address
    /// from AAAA records of two links is listed once for each link. Can hold
    /// the address the answer came from, see [`Collector::add`]. IPv4-mapped
    /// IPv6 addresses are stored as IPv4. Unspecified, multicast and IPv4
    /// broadcast addresses are left out.
    pub addresses: Vec<Address>,
    /// Services.
    pub services: Vec<Service>,
}

impl Device {
    /// Returns the service of `kind`.
    #[must_use]
    pub fn service(&self, kind: ServiceKind) -> Option<&Service> {
        self.services.iter().find(|s| s.kind == kind)
    }

    /// Display name from the first service found.
    #[must_use]
    pub fn name(&self) -> &str {
        [
            ServiceKind::Companion,
            ServiceKind::AirPlay,
            ServiceKind::MediaRemote,
        ]
        .into_iter()
        .find_map(|k| self.service(k))
        .map(|s| s.name.as_str())
        .or_else(|| {
            self.service(ServiceKind::Raop)
                .map(|s| s.name.split_once('@').map_or(s.name.as_str(), |(_, n)| n))
        })
        .unwrap_or(&self.host)
    }

    fn txt(&self, kind: ServiceKind, key: &str) -> Option<&str> {
        self.service(kind)?.txt.get(key)
    }

    /// Stable identifier: AirPlay `deviceid`, else MRP or Companion ids.
    #[must_use]
    pub fn identifier(&self) -> Option<&str> {
        self.txt(ServiceKind::AirPlay, "deviceid")
            .or_else(|| self.txt(ServiceKind::MediaRemote, "UniqueIdentifier"))
            .or_else(|| self.txt(ServiceKind::Companion, "rpMRtID"))
    }

    /// All known ids, in the order of [`identifier`](Self::identifier):
    /// AirPlay `deviceid`, MRP `UniqueIdentifier`, Companion `rpMRtID`.
    /// Missing ids are skipped. An id equal to an earlier one (exact byte
    /// match) is skipped too.
    pub fn identifiers(&self) -> impl Iterator<Item = &str> {
        let ids = [
            self.txt(ServiceKind::AirPlay, "deviceid"),
            self.txt(ServiceKind::MediaRemote, "UniqueIdentifier"),
            self.txt(ServiceKind::Companion, "rpMRtID"),
        ];
        ids.into_iter()
            .enumerate()
            .filter_map(move |(i, id)| id.filter(|id| !ids[..i].contains(&Some(id))))
    }

    /// UID of this device in MRP output device lists, from AirPlay `psi`, or
    /// from `pi` when there is no `psi`, as pyatv does. Speakers of other
    /// makers can have only `pi`.
    /// Use it with `add_outputs`, `remove_outputs` and `set_outputs`.
    #[must_use]
    pub fn output_uid(&self) -> Option<&str> {
        self.txt(ServiceKind::AirPlay, "psi")
            .or_else(|| self.txt(ServiceKind::AirPlay, "pi"))
    }

    /// Model identifier, for example `AppleTV14,1`.
    #[must_use]
    pub fn model(&self) -> Option<&str> {
        self.txt(ServiceKind::AirPlay, "model")
            .or_else(|| self.txt(ServiceKind::Companion, "rpMd"))
            .or_else(|| self.txt(ServiceKind::MediaRemote, "ModelName"))
    }

    /// True for an Apple TV that runs tvOS: [`model`](Self::model) starts
    /// with `AppleTV<major>,` and the major number is 5 or higher and fits
    /// in a `u32` (`AppleTV5,3` is the first tvOS model). The part after
    /// the comma is not checked. False for `HomePod` devices
    /// (`AudioAccessory...`), older Apple TVs and when no model is known.
    /// MRP `ModelName` is a product name such as `Apple TV`, so a model from
    /// it does not match.
    #[must_use]
    pub fn is_apple_tv(&self) -> bool {
        self.model()
            .and_then(|m| m.strip_prefix("AppleTV")?.split_once(','))
            .is_some_and(|(major, _)| {
                major.bytes().all(|b| b.is_ascii_digit())
                    && major.parse::<u32>().is_ok_and(|n| n >= 5)
            })
    }

    /// OS version from AirPlay.
    #[must_use]
    pub fn os_version(&self) -> Option<&str> {
        self.txt(ServiceKind::AirPlay, "osvers")
    }

    /// AirPlay feature bits.
    #[must_use]
    pub fn airplay_features(&self) -> Option<u64> {
        self.txt(ServiceKind::AirPlay, "features")
            .and_then(parse_features)
    }

    /// True when the AirPlay service asks for a password ("Require Password"
    /// in the AirPlay settings of the device): bit `0x80` of AirPlay `flags`.
    /// MRP then connects only with `ClientOptions::airplay_password` of
    /// `ratv`. `None` when the device has no AirPlay service, the service
    /// has no `flags` value, or the value is not a hex number that fits in
    /// 64 bits. The value is from the last TXT record seen, so the error of
    /// the connect decides.
    #[must_use]
    pub fn airplay_password_required(&self) -> Option<bool> {
        self.txt(ServiceKind::AirPlay, "flags")
            .and_then(parse_flags)
            .map(|flags| flags & 0x80 != 0)
    }

    /// True when the settings of the device stop a new client from pairing:
    /// "Allow Access" in its AirPlay settings is "Only People Sharing This
    /// Home". With tvOS 27.3.1, MRP then also fails to connect with stored
    /// credentials, and Companion still connects with them.
    ///
    /// Read from AirPlay `acl` (`1`). When the device has no `acl` value in a
    /// known form, read from bit `0x04` of Companion `rpFl`. `None` when
    /// neither value is there in a known form. The value is from the last TXT
    /// records seen, so the result of pairing decides.
    ///
    /// With tvOS 27.3.1, `acl` had the new value in a scan sent 1.5 s after
    /// a change of the setting. After the setting was turned off, `rpFl` had
    /// it only about 6 s after the change.
    #[must_use]
    pub fn pairing_disabled(&self) -> Option<bool> {
        match self.txt(ServiceKind::AirPlay, "acl") {
            Some("0") => Some(false),
            Some("1") => Some(true),
            _ => self
                .txt(ServiceKind::Companion, "rpFl")
                .and_then(parse_flags)
                .map(|flags| flags & 0x04 != 0),
        }
    }

    /// Address of the first service of `kind`, using the first device address
    /// and its [`scope_id`](Address::scope_id). This can be a link-local IPv6
    /// address with scope id 0, which cannot be used to connect, when no other
    /// address is known.
    #[must_use]
    pub fn socket_addr(&self, kind: ServiceKind) -> Option<SocketAddr> {
        let port = self.service(kind)?.port;
        Some(self.addresses.first()?.socket_addr(port))
    }
}

/// False for addresses that cannot reach a device: unspecified, multicast
/// and the IPv4 broadcast address.
const fn usable(ip: IpAddr) -> bool {
    !ip.is_unspecified() && !ip.is_multicast() && !matches!(ip, IpAddr::V4(v4) if v4.is_broadcast())
}

/// Sort key: IPv4, then IPv6 that is not link-local, then link-local with a
/// scope id, then link-local without one, which cannot be used to connect.
/// The fuzz target `dns` has a copy of this.
const fn address_rank(a: Address) -> u8 {
    match a.ip {
        IpAddr::V4(_) => 0,
        IpAddr::V6(ip) if !ip.is_unicast_link_local() => 1,
        IpAddr::V6(_) if a.scope_id != 0 => 2,
        IpAddr::V6(_) => 3,
    }
}

/// Longest follow-up query in bytes. Keeps the query in one UDP packet.
const MAX_QUERY_LEN: usize = 1200;

/// Most service instances that a collector keeps. The fuzz target `dns`
/// has a copy of this.
const MAX_INSTANCES: usize = 1024;

/// Most hosts with an address that a collector keeps.
const MAX_HOSTS: usize = 1024;

/// Most addresses kept for one host. The fuzz target `dns` has a copy of
/// this.
const MAX_ADDRESSES: usize = 16;

/// Adds a question for a missing record.
fn add_question(q: &mut dns::Query, name: &str, ty: RecordType) {
    // The instance label can contain dots, so it is written as one label.
    match ServiceKind::split(name) {
        Some((kind, label)) if ty != RecordType::A => {
            q.instance_question(label, kind.service_name(), ty);
        }
        _ => {
            q.question(name, ty);
        }
    }
}

#[derive(Debug, Default)]
struct Instance {
    // Name as received; map keys are lower case.
    name: String,
    srv: Option<(u16, String)>,
    txt: Option<Txt>,
    source: Option<Address>,
}

/// Collects records from mDNS responses and groups them into devices.
///
/// Keeps at most 1024 service instances, 1024 hosts with an address and 16
/// addresses for each host. Records for a new instance, host or address
/// past a limit are ignored.
#[derive(Debug, Default)]
pub struct Collector {
    instances: HashMap<String, Instance>,
    addresses: HashMap<String, Vec<Address>>,
}

impl Collector {
    /// Creates an empty collector.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a response. `source` is the address it came from; pass it on each
    /// call. The first source of a service is kept. Its address (with scope
    /// id) is used when the host has no address to connect to: no kept A/AAAA
    /// record, or only link-local IPv6 without a scope id. The scope id of an
    /// IPv6 `source` is given to the link-local addresses of this response (see
    /// [`Address::scope_id`]). The port is not used. A device uses only the
    /// source of its first service, in order of the instance name, ASCII
    /// case ignored. An unspecified, multicast or IPv4 broadcast `source` is
    /// not used as an address; its scope id is still used. Records with TTL 0
    /// are not used.
    pub fn add(&mut self, msg: &[u8], source: Option<SocketAddr>) -> Result<(), dns::Error> {
        let scope_id = match source {
            Some(SocketAddr::V6(a)) => a.scope_id(),
            _ => 0,
        };
        let source = source
            .map(|a| Address::scoped(a.ip().to_canonical(), scope_id))
            .filter(|a| usable(a.ip));
        for record in dns::parse(msg)? {
            // TTL 0 means that the device removed the record.
            if record.ttl == 0 {
                continue;
            }
            match record.data {
                RData::Ptr(instance) => {
                    if ServiceKind::split(&instance).is_some() {
                        self.instance(&instance, source);
                    }
                }
                // Other services, such as `_device-info._tcp`, would never be complete.
                RData::Srv { .. } | RData::Txt(_) if ServiceKind::split(&record.name).is_none() => {
                }
                RData::Srv { port, target } => {
                    if let Some(entry) = self.instance(&record.name, source) {
                        entry.srv = Some((port, target.to_ascii_lowercase()));
                    }
                }
                RData::Txt(data) => {
                    if let Some(entry) = self.instance(&record.name, source) {
                        entry.txt = Some(Txt::parse(data));
                    }
                }
                RData::A(ip) => self.address(&record.name, IpAddr::V4(ip).into()),
                // An IPv4-mapped address counts as IPv4.
                RData::Aaaa(ip) => {
                    let ip = IpAddr::V6(ip).to_canonical();
                    self.address(&record.name, Address::scoped(ip, scope_id));
                }
                RData::Other => {}
            }
        }
        Ok(())
    }

    /// Returns the instance `name` and adds it when it is not known. None
    /// for a new instance when [`MAX_INSTANCES`] are known.
    fn instance(&mut self, name: &str, source: Option<Address>) -> Option<&mut Instance> {
        let full = self.instances.len() >= MAX_INSTANCES;
        let entry = match self.instances.entry(name.to_ascii_lowercase()) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(_) if full => return None,
            Entry::Vacant(e) => e.insert(Instance::default()),
        };
        if entry.name.is_empty() {
            name.clone_into(&mut entry.name);
        }
        entry.source = entry.source.or(source);
        Some(entry)
    }

    /// Adds `addr` to `host`. A known scope id replaces 0 for the same IP,
    /// and an address with scope id 0 is not added when the IP is known.
    /// Addresses that are not [`usable`] are left out. A new host is not
    /// added when [`MAX_HOSTS`] are known, and a new address is not added
    /// when the host has [`MAX_ADDRESSES`].
    fn address(&mut self, host: &str, addr: Address) {
        if !usable(addr.ip) {
            return;
        }
        let full = self.addresses.len() >= MAX_HOSTS;
        let list = match self.addresses.entry(host.to_ascii_lowercase()) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(_) if full => return,
            Entry::Vacant(e) => e.insert(Vec::new()),
        };
        let mut same_ip = list.iter_mut().filter(|a| a.ip == addr.ip);
        let known = if addr.scope_id == 0 {
            same_ip.next().is_some()
        } else if let Some(a) = same_ip.find(|a| a.scope_id == 0 || a.scope_id == addr.scope_id) {
            a.scope_id = addr.scope_id;
            true
        } else {
            false
        };
        if !known && list.len() < MAX_ADDRESSES {
            list.push(addr);
        }
    }

    /// Builds the queries for all SRV/TXT/A records that are still missing.
    /// Gives nothing when no record is missing. Each query is at most 1200
    /// bytes, except a query with one question that is longer than that.
    pub fn follow_up_queries(&self) -> impl Iterator<Item = Vec<u8>> + '_ {
        let mut missing = self.missing();
        // A query with the one question that did not fit in the query before.
        let mut carry: Option<dns::Query> = None;
        std::iter::from_fn(move || {
            let mut q = if let Some(q) = carry.take() {
                q
            } else {
                let (name, ty) = missing.next()?;
                let mut q = dns::Query::new();
                add_question(&mut q, name, ty);
                q
            };
            for (name, ty) in missing.by_ref() {
                let len = q.len();
                add_question(&mut q, name, ty);
                if q.len() > MAX_QUERY_LEN {
                    carry = Some(q.split_last(len));
                    break;
                }
            }
            Some(q.finish())
        })
    }

    /// True when at least one service was found and no records are missing.
    /// When the host limit is reached, a service whose host was not kept
    /// stays incomplete, unless [`add`](Self::add) got a source address
    /// that can be used for it.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        !self.instances.is_empty() && self.missing().next().is_none()
    }

    /// Names and types of records that are still missing.
    fn missing(&self) -> impl Iterator<Item = (&str, RecordType)> {
        self.instances.iter().flat_map(|(name, inst)| {
            let host = inst
                .srv
                .as_ref()
                .filter(|(_, host)| !self.addresses.contains_key(host) && inst.source.is_none())
                .map(|(_, host)| (host.as_str(), RecordType::A));
            [
                inst.srv
                    .is_none()
                    .then_some((name.as_str(), RecordType::SRV)),
                inst.txt
                    .is_none()
                    .then_some((name.as_str(), RecordType::TXT)),
                host,
            ]
            .into_iter()
            .flatten()
        })
    }

    /// Returns all devices with at least one service that has a SRV record.
    #[must_use]
    pub fn devices(&self) -> Vec<Device> {
        self.build(|_| true)
    }

    /// Like [`devices`](Self::devices), but uses only services with all
    /// records: SRV, TXT and an address.
    #[must_use]
    pub fn complete_devices(&self) -> Vec<Device> {
        self.build(|inst| {
            inst.txt.is_some()
                && inst.srv.as_ref().is_some_and(|(_, host)| {
                    inst.source.is_some() || self.addresses.contains_key(host)
                })
        })
    }

    fn build(&self, include: impl Fn(&Instance) -> bool) -> Vec<Device> {
        let mut devices: Vec<Device> = Vec::new();
        let mut keys: Vec<&String> = self.instances.keys().collect();
        keys.sort();
        for key in keys {
            let inst = &self.instances[key];
            if !include(inst) {
                continue;
            }
            let (Some((port, host)), Some((kind, label))) =
                (&inst.srv, ServiceKind::split(&inst.name))
            else {
                continue;
            };
            let service = Service {
                kind,
                name: label.to_owned(),
                port: *port,
                txt: inst.txt.clone().unwrap_or_default(),
            };
            let index = devices
                .iter()
                .position(|d| d.host == *host)
                .unwrap_or_else(|| {
                    let mut addresses = self.addresses.get(host).cloned().unwrap_or_default();
                    // The source helps when no address can be used: none, or
                    // only link-local IPv6 without a scope id.
                    if addresses.iter().all(|a| address_rank(*a) == 3)
                        && let Some(src) = inst.source
                    {
                        addresses.retain(|a| a.ip != src.ip);
                        addresses.push(src);
                    }
                    addresses.sort_by_key(|a| address_rank(*a));
                    // With the source, the list can be one over the limit.
                    addresses.truncate(MAX_ADDRESSES);
                    devices.push(Device {
                        host: host.clone(),
                        addresses,
                        services: Vec::new(),
                    });
                    devices.len() - 1
                });
            devices[index].services.push(service);
        }
        devices
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};

    use super::*;
    use crate::MDNS_PORT;
    use crate::dns::Response;

    const CL: &str = "Living Room._companion-link._tcp.local";
    const AP: &str = "Living Room._airplay._tcp.local";
    const RAOP: &str = "AABBCCDDEEFF@Living Room._raop._tcp.local";
    const HOST: &str = "Living-Room.local";

    fn full_response() -> Vec<u8> {
        let mut r = Response::new();
        r.ptr("_companion-link._tcp.local", CL)
            .srv(CL, 49153, HOST)
            .txt(CL, &["rpMd=AppleTV14,1", "rpMRtID=ABC"])
            .ptr("_airplay._tcp.local", AP)
            .srv(AP, 7000, HOST)
            .txt(
                AP,
                &[
                    "deviceid=AA:BB:CC:DD:EE:FF",
                    "features=0x4A7FDFD5,0xBC157FDE",
                    "model=AppleTV14,1",
                    "osvers=26.0",
                    "psi=DC737A0E-DD5A-4106-8EF9-26D98ED1AEC0",
                ],
            )
            .ptr("_raop._tcp.local", RAOP)
            .srv(RAOP, 7000, HOST)
            .txt(RAOP, &["am=AppleTV14,1"])
            .aaaa(HOST, Ipv6Addr::LOCALHOST)
            .a(HOST, Ipv4Addr::new(10, 0, 0, 2))
            .a(HOST, Ipv4Addr::new(10, 0, 0, 2));
        r.finish()
    }

    #[test]
    fn groups_services_by_host() {
        let mut c = Collector::new();
        c.add(&full_response(), None).unwrap();
        assert!(c.follow_up_queries().next().is_none());
        let devices = c.devices();
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.name(), "Living Room");
        assert_eq!(d.host, "living-room.local");
        assert_eq!(
            d.addresses,
            [
                IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2)).into(),
                IpAddr::V6(Ipv6Addr::LOCALHOST).into()
            ]
        );
        assert_eq!(d.services.len(), 3);
        assert_eq!(d.identifier(), Some("AA:BB:CC:DD:EE:FF"));
        assert_eq!(d.output_uid(), Some("DC737A0E-DD5A-4106-8EF9-26D98ED1AEC0"));
        assert_eq!(d.model(), Some("AppleTV14,1"));
        assert_eq!(d.os_version(), Some("26.0"));
        assert_eq!(d.airplay_features(), Some(0xBC15_7FDE_4A7F_DFD5));
        assert_eq!(
            d.socket_addr(ServiceKind::Companion),
            Some("10.0.0.2:49153".parse().unwrap())
        );
        assert_eq!(d.socket_addr(ServiceKind::MediaRemote), None);
    }

    #[test]
    fn fallbacks() {
        let mut r = Response::new();
        r.srv(RAOP, 7000, HOST);
        let mut c = Collector::new();
        let src = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 9));
        c.add(&r.finish(), Some(SocketAddr::new(src, MDNS_PORT)))
            .unwrap();
        let d = &c.devices()[0];
        assert_eq!(d.name(), "Living Room");
        assert_eq!(d.addresses, [src.into()]);
        assert_eq!(d.identifier(), None);
        assert_eq!(d.model(), None);

        let mut r = Response::new();
        r.srv("Den._mediaremotetv._tcp.local", 49152, "den.local")
            .txt(
                "Den._mediaremotetv._tcp.local",
                &["UniqueIdentifier=U1", "ModelName=Apple TV"],
            );
        let mut c = Collector::new();
        c.add(&r.finish(), None).unwrap();
        let d = &c.devices()[0];
        assert_eq!(d.identifier(), Some("U1"));
        assert_eq!(d.output_uid(), None);
        assert_eq!(d.model(), Some("Apple TV"));
        assert_eq!(d.addresses, []);
        assert_eq!(d.socket_addr(ServiceKind::MediaRemote), None);

        let d = Device {
            host: "h".into(),
            addresses: vec![],
            services: vec![],
        };
        assert_eq!(d.name(), "h");
    }

    fn device(services: &[(ServiceKind, &[&str])]) -> Device {
        let services = services
            .iter()
            .map(|&(kind, items)| {
                let mut data = Vec::new();
                for item in items {
                    data.push(u8::try_from(item.len()).unwrap());
                    data.extend_from_slice(item.as_bytes());
                }
                Service {
                    kind,
                    name: "x".into(),
                    port: 1,
                    txt: Txt::parse(&data),
                }
            })
            .collect();
        Device {
            host: "h.local".into(),
            addresses: vec![],
            services,
        }
    }

    #[test]
    fn output_uid_is_psi_or_pi() {
        let uid = |items: &[&str]| {
            device(&[(ServiceKind::AirPlay, items)])
                .output_uid()
                .map(str::to_owned)
        };
        assert_eq!(uid(&["psi=S", "pi=P"]).as_deref(), Some("S"));
        assert_eq!(uid(&["pi=P", "psi=S"]).as_deref(), Some("S"));
        // Speakers of other makers can have only `pi`.
        assert_eq!(
            uid(&["model=One", "pi=AA:BB:CC:DD:EE:FF"]).as_deref(),
            Some("AA:BB:CC:DD:EE:FF")
        );
        assert_eq!(uid(&["model=One"]), None);
    }

    #[test]
    fn identifiers_in_order_without_repeats() {
        let d = device(&[
            (ServiceKind::Companion, &["rpMRtID=U1"]),
            (ServiceKind::MediaRemote, &["UniqueIdentifier=U1"]),
            (ServiceKind::AirPlay, &["deviceid=AA:BB"]),
        ]);
        assert!(d.identifiers().eq(["AA:BB", "U1"]));
        assert_eq!(d.identifiers().next(), d.identifier());

        let d = device(&[
            (ServiceKind::Companion, &["rpMRtID=C1"]),
            (ServiceKind::MediaRemote, &["UniqueIdentifier=M1"]),
            (ServiceKind::AirPlay, &["deviceid=AA:BB"]),
        ]);
        assert!(d.identifiers().eq(["AA:BB", "M1", "C1"]));
        assert_eq!(d.identifiers().next(), d.identifier());

        // Repeat of the first id; ids that differ only in case are kept.
        let d = device(&[
            (ServiceKind::Companion, &["rpMRtID=AA:BB"]),
            (ServiceKind::MediaRemote, &["UniqueIdentifier=aa:bb"]),
            (ServiceKind::AirPlay, &["deviceid=AA:BB"]),
        ]);
        assert!(d.identifiers().eq(["AA:BB", "aa:bb"]));

        let d = device(&[(ServiceKind::Companion, &["rpMRtID=C1"])]);
        assert!(d.identifiers().eq(["C1"]));
        assert_eq!(d.identifier(), Some("C1"));

        let d = device(&[(ServiceKind::Raop, &["am=AppleTV14,1"])]);
        assert_eq!(d.identifiers().next(), None);
        assert_eq!(d.identifier(), None);
    }

    #[test]
    fn airplay_password_required_from_flags() {
        let required = |kind, item: &str| device(&[(kind, &[item])]).airplay_password_required();
        // Values of an Apple TV 4K with tvOS 27.3.1, "Require Password" off
        // and on.
        assert_eq!(required(ServiceKind::AirPlay, "flags=0x18644"), Some(false));
        assert_eq!(required(ServiceKind::AirPlay, "flags=0x184c4"), Some(true));
        assert_eq!(required(ServiceKind::AirPlay, "flags=80"), Some(true));
        assert_eq!(required(ServiceKind::AirPlay, "model=AppleTV14,1"), None);
        assert_eq!(required(ServiceKind::AirPlay, "flags=0x8z"), None);
        assert_eq!(required(ServiceKind::AirPlay, "flags="), None);
        assert_eq!(required(ServiceKind::AirPlay, "sf=0x184c4"), None);
        assert_eq!(required(ServiceKind::AirPlay, "pw=true"), None);
        assert_eq!(required(ServiceKind::Raop, "sf=0x184c4"), None);
        assert_eq!(required(ServiceKind::Raop, "flags=0x184c4"), None);
        let d = device(&[
            (ServiceKind::AirPlay, &["model=AppleTV14,1"]),
            (ServiceKind::Raop, &["sf=0x184c4"]),
        ]);
        assert_eq!(d.airplay_password_required(), None);
    }

    #[test]
    fn pairing_disabled_from_acl_and_rpfl() {
        let both = |acl: &str, rpfl: &str| {
            device(&[
                (ServiceKind::AirPlay, &[acl]),
                (ServiceKind::Companion, &[rpfl]),
            ])
            .pairing_disabled()
        };
        // Values of an Apple TV 4K with tvOS 27.3.1, "Allow Access" set to
        // "Everyone", "Anyone on the Same Network" and "Only People Sharing
        // This Home".
        assert_eq!(both("acl=0", "rpFl=0x367A2"), Some(false));
        assert_eq!(both("acl=0", "rpFl=0x36782"), Some(false));
        assert_eq!(both("acl=1", "rpFl=0x367A6"), Some(true));
        // The two values do not agree: `acl` decides.
        assert_eq!(both("acl=0", "rpFl=0x367A6"), Some(false));
        assert_eq!(both("acl=1", "rpFl=0x36782"), Some(true));
        // One value is missing or not in a known form.
        assert_eq!(both("acl=2", "rpFl=0x36782"), Some(false));
        assert_eq!(both("acl=2", "rpFl=0x367A6"), Some(true));
        assert_eq!(both("acl=0", "rpFl=0x3z"), Some(false));
        assert_eq!(both("acl=1", "rpMd=AppleTV14,1"), Some(true));
        assert_eq!(both("model=AppleTV14,1", "rpfl=4"), Some(true));
        for acl in ["acl=2", "acl=", "acl=01", "acl=true", "model=AppleTV14,1"] {
            for rpfl in [
                "rpFl=",
                "rpFl=0x",
                "rpFl=0x3z",
                "rpFl=+4",
                "rpMd=AppleTV14,1",
            ] {
                assert_eq!(both(acl, rpfl), None, "{acl} {rpfl}");
            }
        }

        let one = |kind, item: &str| device(&[(kind, &[item])]).pairing_disabled();
        assert_eq!(one(ServiceKind::AirPlay, "acl=1"), Some(true));
        assert_eq!(one(ServiceKind::AirPlay, "acl=0"), Some(false));
        assert_eq!(one(ServiceKind::Companion, "rpFl=0x36782"), Some(false));
        assert_eq!(one(ServiceKind::Companion, "rpFl=0x367A6"), Some(true));
        // Each value is read only from its own service.
        assert_eq!(one(ServiceKind::AirPlay, "rpFl=0x367A6"), None);
        assert_eq!(one(ServiceKind::Companion, "acl=1"), None);
        let d = device(&[(ServiceKind::Raop, &["acl=1", "rpFl=0x367A6"])]);
        assert_eq!(d.pairing_disabled(), None);
    }

    #[test]
    fn is_apple_tv_by_model() {
        let airplay = |model: &str| {
            let item = format!("model={model}");
            device(&[(ServiceKind::AirPlay, &[item.as_str()])]).is_apple_tv()
        };
        for model in [
            "AppleTV5,3",
            "AppleTV6,2",
            "AppleTV11,1",
            "AppleTV14,1",
            "AppleTV14,",
        ] {
            assert!(airplay(model), "{model}");
        }
        for model in [
            "AudioAccessory5,1",
            "AudioAccessory1,1",
            "AppleTV3,2",
            "AppleTV2,1",
            "AppleTV4,1",
            "AppleTV",
            "AppleTV14",
            "AppleTV,1",
            "AppleTV+5,1",
            "AppleTVx,1",
            "AppleTV99999999999,1",
            "appletv14,1",
            "",
        ] {
            assert!(!airplay(model), "{model}");
        }

        // Without AirPlay, Companion `rpMd` has the same form.
        let d = device(&[(ServiceKind::Companion, &["rpMd=AppleTV14,1"])]);
        assert!(d.is_apple_tv());
        let d = device(&[(ServiceKind::Companion, &["rpMd=AudioAccessory5,1"])]);
        assert!(!d.is_apple_tv());
        // AirPlay model wins over Companion.
        let d = device(&[
            (ServiceKind::Companion, &["rpMd=AppleTV14,1"]),
            (ServiceKind::AirPlay, &["model=AudioAccessory5,1"]),
        ]);
        assert!(!d.is_apple_tv());
        // MRP `ModelName` is a product name.
        let d = device(&[(ServiceKind::MediaRemote, &["ModelName=Apple TV"])]);
        assert_eq!(d.model(), Some("Apple TV"));
        assert!(!d.is_apple_tv());
        let d = device(&[(ServiceKind::Raop, &["am=AppleTV14,1"])]);
        assert!(!d.is_apple_tv());
    }

    #[test]
    fn follow_up_for_missing_records() {
        let mut r = Response::new();
        r.ptr("_airplay._tcp.local", AP)
            .ptr("_other._tcp.local", "x._other._tcp.local");
        let mut c = Collector::new();
        assert!(!c.is_complete());
        // Unknown services are ignored.
        let mut info = Response::new();
        info.txt("Living Room._device-info._tcp.local", &["model=J105aAP"]);
        c.add(&info.finish(), None).unwrap();
        assert!(c.follow_up_queries().next().is_none());
        c.add(&r.finish(), None).unwrap();
        assert_eq!(c.devices(), []);
        assert!(!c.is_complete());
        let q = c.follow_up_queries().next().unwrap();
        assert_eq!(q[4..6], [0, 2]);

        let mut r = Response::new();
        r.srv(AP, 7000, HOST).txt(AP, &[]);
        c.add(&r.finish(), None).unwrap();
        let q = c.follow_up_queries().next().unwrap();
        assert_eq!(q[4..6], [0, 1]);
        assert_eq!(c.devices()[0].addresses.len(), 0);
        assert_eq!(c.complete_devices(), []);
        assert!(!c.is_complete());

        let mut r = Response::new();
        r.a(HOST, Ipv4Addr::new(10, 0, 0, 2));
        c.add(&r.finish(), None).unwrap();
        assert!(c.follow_up_queries().next().is_none());
        assert!(c.is_complete());
        assert_eq!(c.complete_devices(), c.devices());
    }

    #[test]
    fn follow_up_queries_fit_one_packet_each() {
        let questions = |q: &[u8]| usize::from(u16::from_be_bytes([q[4], q[5]]));
        let collector = |instances: usize| {
            let mut c = Collector::new();
            // 100 PTR records per response keep each response small.
            for start in (0..instances).step_by(100) {
                let mut r = Response::new();
                for i in start..instances.min(start + 100) {
                    r.ptr(
                        "_airplay._tcp.local",
                        &format!("Room {i:05}._airplay._tcp.local"),
                    );
                }
                c.add(&r.finish(), None).unwrap();
            }
            c
        };
        // Header, then per question: label `Room 00000` (11 bytes), service
        // name (21 bytes), type and class (4 bytes).
        let question_len = 11 + 21 + 4;
        let fit = (MAX_QUERY_LEN - 12) / question_len;

        // SRV and TXT are missing for each instance. The large case fills
        // the collector.
        for instances in [100, MAX_INSTANCES] {
            let c = collector(instances);
            let missing = instances * 2;
            assert_eq!(c.missing().count(), missing);
            let mut asked = std::collections::HashSet::new();
            let mut queries = 0;
            for q in c.follow_up_queries() {
                queries += 1;
                assert!(q.len() <= MAX_QUERY_LEN);
                assert_eq!(q.len(), 12 + questions(&q) * question_len);
                assert_eq!(dns::parse(&q).unwrap(), []);
                for question in q[12..].chunks(question_len) {
                    assert!(asked.insert(question.to_vec()));
                }
            }
            // Each missing record is asked for once, and only the last
            // query has room left.
            assert_eq!(asked.len(), missing);
            assert_eq!(queries, missing.div_ceil(fit));
        }

        // A small case gives one query with all questions.
        let c = collector(3);
        let queries: Vec<_> = c.follow_up_queries().collect();
        assert_eq!(queries.len(), 1);
        assert_eq!(questions(&queries[0]), 6);
        assert_eq!(c.missing().count(), 6);
        assert_eq!(dns::parse(&queries[0]).unwrap(), []);
    }

    #[test]
    fn instances_past_the_limit_are_ignored() {
        let name = |i: usize| format!("Room {i:05}._airplay._tcp.local");
        let count = MAX_INSTANCES + 100;
        let mut c = Collector::new();
        // 100 PTR records per response keep each response small.
        for start in (0..count).step_by(100) {
            let mut r = Response::new();
            for i in start..count.min(start + 100) {
                r.ptr("_airplay._tcp.local", &name(i));
            }
            c.add(&r.finish(), None).unwrap();
        }
        assert_eq!(c.instances.len(), MAX_INSTANCES);
        assert_eq!(c.missing().count(), MAX_INSTANCES * 2);

        // SRV and TXT of a new instance are ignored. A known instance
        // still takes them.
        let mut r = Response::new();
        r.srv(&name(MAX_INSTANCES), 7000, HOST)
            .txt(&name(MAX_INSTANCES), &[])
            .srv(&name(0), 7000, HOST)
            .txt(&name(0), &[]);
        c.add(&r.finish(), None).unwrap();
        assert_eq!(c.instances.len(), MAX_INSTANCES);
        let devices = c.devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].services.len(), 1);
        assert_eq!(devices[0].name(), "Room 00000");
    }

    #[test]
    fn hosts_past_the_limit_are_ignored() {
        let host = |i: usize| format!("host-{i}.local");
        let count = MAX_HOSTS + 100;
        let mut c = Collector::new();
        for start in (0..count).step_by(100) {
            let mut r = Response::new();
            for i in start..count.min(start + 100) {
                r.a(&host(i), Ipv4Addr::new(10, 0, 0, 1));
            }
            c.add(&r.finish(), None).unwrap();
        }
        assert_eq!(c.addresses.len(), MAX_HOSTS);
        assert!(c.addresses.contains_key(&host(0)));
        assert!(!c.addresses.contains_key(&host(MAX_HOSTS)));

        // A known host still takes a new address.
        let mut r = Response::new();
        r.a(&host(0), Ipv4Addr::new(10, 0, 0, 2));
        c.add(&r.finish(), None).unwrap();
        assert_eq!(c.addresses[&host(0)].len(), 2);

        // A service on a host that is not kept is complete with a source:
        // no A question, and the source is the address.
        let source: SocketAddr = "10.0.0.9:5353".parse().unwrap();
        let mut r = Response::new();
        r.srv(CL, 49153, "new-host.local")
            .txt(CL, &[])
            .a("new-host.local", Ipv4Addr::new(10, 0, 0, 3));
        c.add(&r.finish(), Some(source)).unwrap();
        assert_eq!(c.addresses.len(), MAX_HOSTS);
        assert!(c.missing().all(|(_, ty)| ty != RecordType::A));
        assert!(c.is_complete());
        let devices = c.complete_devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].host, "new-host.local");
        assert_eq!(devices[0].addresses, [Address::from(source.ip())]);

        // Without a source, the A question stays and the service is not
        // complete.
        let mut r = Response::new();
        r.srv(AP, 7000, "other-host.local")
            .txt(AP, &[])
            .a("other-host.local", Ipv4Addr::new(10, 0, 0, 4));
        c.add(&r.finish(), None).unwrap();
        assert_eq!(c.addresses.len(), MAX_HOSTS);
        let missing: Vec<_> = c.missing().collect();
        assert_eq!(missing, [("other-host.local", RecordType::A)]);
        assert!(!c.is_complete());
        let devices = c.complete_devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].host, "new-host.local");
        assert_eq!(c.devices().len(), 2);
    }

    #[test]
    fn addresses_past_the_limit_are_ignored() {
        let ll = |i: u16| Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, i);
        let limit = u16::try_from(MAX_ADDRESSES).unwrap();
        let host = HOST.to_ascii_lowercase();
        // Link-local addresses from an IPv4 packet have no scope id.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]);
        for i in 1..=limit + 4 {
            r.aaaa(HOST, ll(i));
        }
        let mut c = Collector::new();
        c.add(&r.finish(), Some("10.0.0.2:5353".parse().unwrap()))
            .unwrap();
        let first: Vec<Address> = (1..=limit).map(|i| IpAddr::V6(ll(i)).into()).collect();
        assert_eq!(c.addresses[&host], first);

        // The source is added, and the device has no more addresses than
        // the limit.
        let d = &c.devices()[0];
        assert_eq!(d.addresses.len(), MAX_ADDRESSES);
        assert_eq!(d.addresses[0].to_string(), "10.0.0.2");
        assert_eq!(d.addresses[1..], first[..MAX_ADDRESSES - 1]);

        // A scope id for a known address is still stored. The address
        // past the limit stays out.
        let mut r = Response::new();
        r.aaaa(HOST, ll(1)).aaaa(HOST, ll(limit + 4));
        let src = SocketAddr::V6(SocketAddrV6::new(ll(1), MDNS_PORT, 0, 5));
        c.add(&r.finish(), Some(src)).unwrap();
        let list = &c.addresses[&host];
        assert_eq!(list.len(), MAX_ADDRESSES);
        assert_eq!(list[0].scope_id, 5);
        assert!(list.iter().all(|a| a.ip != IpAddr::V6(ll(limit + 4))));
    }

    #[test]
    fn follow_up_keeps_dots_in_instance_label() {
        let instance = "Apt. 3._airplay._tcp.local";
        let mut r = Response::new();
        r.ptr("_airplay._tcp.local", instance);
        let mut c = Collector::new();
        c.add(&r.finish(), None).unwrap();
        let q = c.follow_up_queries().next().unwrap();
        assert_eq!(q[4..6], [0, 2]);
        let name = b"\x06apt. 3\x08_airplay\x04_tcp\x05local\x00";
        let mut want = Vec::new();
        for ty in [RecordType::SRV, RecordType::TXT] {
            want.extend_from_slice(name);
            want.extend_from_slice(&ty.0.to_be_bytes());
            want.extend_from_slice(&[0, 1]);
        }
        assert_eq!(q[12..], want);

        // The host name of the A question is split at dots.
        let mut r = Response::new();
        r.srv(instance, 7000, HOST).txt(instance, &[]);
        c.add(&r.finish(), None).unwrap();
        let q = c.follow_up_queries().next().unwrap();
        assert_eq!(q[4..6], [0, 1]);
        let mut want = Vec::new();
        dns::write_name(&mut want, &HOST.to_ascii_lowercase());
        want.extend_from_slice(&[0, 1, 0, 1]);
        assert_eq!(q[12..], want);
        assert_eq!(c.devices()[0].name(), "Apt. 3");
    }

    #[test]
    fn ttl_zero_records_not_used() {
        let mut target = Vec::new();
        dns::write_name(&mut target, AP);
        let mut r = Response::new();
        r.record("_airplay._tcp.local", RecordType::PTR, 0, &target)
            .record(HOST, RecordType::A, 0, &[10, 0, 0, 9]);
        let mut c = Collector::new();
        c.add(&r.finish(), None).unwrap();
        assert!(c.follow_up_queries().next().is_none());
        assert!(!c.is_complete());
        assert_eq!(c.devices(), []);

        // One packet with a PTR record that is used, and SRV, TXT, A and
        // AAAA records with TTL 0 that are not.
        let mut srv = vec![0, 0, 0, 0, 0x1B, 0x58];
        dns::write_name(&mut srv, HOST);
        let mut r = Response::new();
        r.record("_airplay._tcp.local", RecordType::PTR, 1, &target)
            .record(AP, RecordType::SRV, 0, &srv)
            .record(AP, RecordType::TXT, 0, b"\x0adeviceid=1")
            .record(HOST, RecordType::A, 0, &[10, 0, 0, 9])
            .record(HOST, RecordType::AAAA, 0, &[0xFD; 16]);
        c.add(&r.finish(), None).unwrap();
        assert!(!c.is_complete());
        // SRV and TXT are still missing.
        let q = c.follow_up_queries().next().unwrap();
        assert_eq!(q[4..6], [0, 2]);

        // The same records with a TTL above 0 are used.
        let mut r = Response::new();
        r.record(AP, RecordType::SRV, 1, &srv)
            .record(AP, RecordType::TXT, 1, b"\x0adeviceid=1")
            .record(HOST, RecordType::A, 1, &[10, 0, 0, 2])
            .record(HOST, RecordType::A, 0, &[10, 0, 0, 9]);
        c.add(&r.finish(), None).unwrap();
        assert!(c.is_complete());
        let devices = c.devices();
        assert_eq!(
            devices[0].addresses,
            [Address::from("10.0.0.2".parse::<IpAddr>().unwrap())]
        );
        assert_eq!(devices[0].identifier(), Some("1"));
    }

    #[test]
    fn query_has_all_services() {
        let q = crate::query(crate::DEFAULT_SERVICES);
        assert_eq!(q[4..6], [0, 4]);
        assert_eq!(ServiceKind::split("bad"), None);
        assert_eq!(ServiceKind::split("x_airplay._tcp.local"), None);
    }

    #[test]
    fn empty_label_is_no_service() {
        for kind in ServiceKind::ALL {
            let inst = format!(".{}", kind.service_name());
            assert_eq!(ServiceKind::split(&inst), None);
            assert_eq!(ServiceKind::split(&inst[1..]), None);
        }
    }

    #[test]
    fn mapped_source_is_ipv4() {
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]);
        let mut c = Collector::new();
        c.add(&r.finish(), Some("[::ffff:10.0.0.9]:5353".parse().unwrap()))
            .unwrap();
        let d = &c.devices()[0];
        assert_eq!(d.addresses, [Address::from(IpAddr::from([10, 0, 0, 9]))]);
    }

    #[test]
    fn unusable_addresses_left_out() {
        let mut r = Response::new();
        r.srv(CL, 49153, HOST)
            .txt(CL, &[])
            .a(HOST, Ipv4Addr::UNSPECIFIED)
            .a(HOST, Ipv4Addr::new(224, 0, 0, 251))
            .a(HOST, Ipv4Addr::BROADCAST)
            .aaaa(HOST, Ipv6Addr::UNSPECIFIED)
            .aaaa(HOST, "ff02::fb".parse().unwrap())
            .aaaa(HOST, Ipv4Addr::UNSPECIFIED.to_ipv6_mapped());
        let msg = r.finish();
        let mut c = Collector::new();
        c.add(&msg, Some("0.0.0.0:5353".parse().unwrap())).unwrap();
        // No address is known yet, so A is still asked for (one question).
        assert!(!c.is_complete());
        assert_eq!(c.follow_up_queries().next().unwrap()[4..6], [0, 1]);
        assert_eq!(c.complete_devices(), []);
        assert_eq!(c.devices()[0].addresses, []);

        // A usable source is used instead.
        c.add(&msg, Some("10.0.0.9:5353".parse().unwrap())).unwrap();
        assert!(c.is_complete());
        let d = &c.complete_devices()[0];
        assert_eq!(d.addresses, [Address::from(IpAddr::from([10, 0, 0, 9]))]);
    }

    #[test]
    fn mapped_aaaa_is_ipv4() {
        let mut r = Response::new();
        r.srv(CL, 49153, HOST)
            .txt(CL, &[])
            .a(HOST, Ipv4Addr::new(10, 0, 0, 1))
            .aaaa(HOST, Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped());
        let mut c = Collector::new();
        c.add(&r.finish(), None).unwrap();
        let d = &c.devices()[0];
        assert_eq!(d.addresses, [Address::from(IpAddr::from([10, 0, 0, 1]))]);

        // A mapped AAAA alone, from a scoped IPv6 source: IPv4 with scope id
        // 0, and the source is not added.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST)
            .txt(CL, &[])
            .aaaa(HOST, Ipv4Addr::new(10, 0, 0, 1).to_ipv6_mapped());
        let mut c = Collector::new();
        let source = SocketAddr::V6(SocketAddrV6::new("fe80::9".parse().unwrap(), 5353, 0, 3));
        c.add(&r.finish(), Some(source)).unwrap();
        let d = &c.devices()[0];
        assert_eq!(d.addresses, [Address::from(IpAddr::from([10, 0, 0, 1]))]);
    }

    #[test]
    fn scoped_link_local_before_unscoped() {
        let ll_a: Ipv6Addr = "fe80::a".parse().unwrap();
        let ll_b: Ipv6Addr = "fe80::b".parse().unwrap();
        let mut c = Collector::new();
        // From an IPv4 packet: no scope id.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]).aaaa(HOST, ll_a);
        c.add(&r.finish(), Some("10.0.0.2:5353".parse().unwrap()))
            .unwrap();
        let mut r = Response::new();
        r.aaaa(HOST, ll_b);
        let src = SocketAddr::V6(SocketAddrV6::new(ll_b, MDNS_PORT, 0, 5));
        c.add(&r.finish(), Some(src)).unwrap();
        let d = &c.devices()[0];
        assert_eq!(d.addresses[0].to_string(), "fe80::b%5");
        assert_eq!(d.addresses[1].to_string(), "fe80::a");
    }

    #[test]
    fn source_when_only_unscoped_link_local() {
        let ll: Ipv6Addr = "fe80::a".parse().unwrap();
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]).aaaa(HOST, ll);
        let mut c = Collector::new();
        // From an IPv4 packet: the AAAA record has no scope id.
        c.add(&r.finish(), Some("10.0.0.2:5353".parse().unwrap()))
            .unwrap();
        let d = &c.devices()[0];
        assert_eq!(d.addresses[0].to_string(), "10.0.0.2");
        assert_eq!(d.addresses[1].to_string(), "fe80::a");
        assert_eq!(c.complete_devices()[0].addresses, d.addresses);

        // The first source of a service is kept.
        let mut c = Collector::new();
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).aaaa(HOST, ll);
        c.add(&r.finish(), Some("10.0.0.2:5353".parse().unwrap()))
            .unwrap();
        let mut r = Response::new();
        r.txt(CL, &[]);
        c.add(&r.finish(), Some("10.0.0.3:5353".parse().unwrap()))
            .unwrap();
        assert_eq!(c.devices()[0].addresses[0].to_string(), "10.0.0.2");

        // The same IP with a scope id replaces the unscoped one.
        let mut c = Collector::new();
        let mut r = Response::new();
        r.aaaa(HOST, ll);
        c.add(&r.finish(), Some("10.0.0.2:5353".parse().unwrap()))
            .unwrap();
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]);
        let src = SocketAddr::V6(SocketAddrV6::new(ll, MDNS_PORT, 0, 5));
        c.add(&r.finish(), Some(src)).unwrap();
        assert_eq!(c.devices()[0].addresses.len(), 1);
        assert_eq!(c.devices()[0].addresses[0].to_string(), "fe80::a%5");
    }

    #[test]
    fn split_non_ascii() {
        assert_eq!(
            ServiceKind::split("Wohnzimmer Ü._airplay._tcp.local"),
            Some((ServiceKind::AirPlay, "Wohnzimmer Ü"))
        );
        assert_eq!(
            ServiceKind::split("😀._raop._tcp.local"),
            Some((ServiceKind::Raop, "😀"))
        );
        // Multi-byte chars at the cut, for each kind.
        for kind in ServiceKind::ALL {
            let len = kind.service_name().len() + 1;
            for name in ["é", "€", "😀", "éé", "a€", "€a"] {
                let s = name.repeat(len);
                assert_eq!(ServiceKind::split(&s), None);
                let s = format!("{name}{}", &kind.service_name()[1..]);
                assert_eq!(ServiceKind::split(&s), None);
            }
        }
        let mut r = Response::new();
        let inst = "Kök 😀._companion-link._tcp.local";
        r.ptr("_companion-link._tcp.local", inst)
            .srv(inst, 49153, HOST)
            .txt(inst, &[]);
        let mut c = Collector::new();
        c.add(&r.finish(), None).unwrap();
        assert_eq!(c.devices()[0].name(), "Kök 😀");
    }

    proptest::proptest! {
        #[test]
        fn split_never_panics(label in "\\PC*", tail in "\\PC{0,30}") {
            let _ = ServiceKind::split(&label);
            let _ = ServiceKind::split(&format!("{label}{tail}._tcp.local"));
        }
    }

    #[test]
    fn scope_id_for_link_local() {
        let ll: Ipv6Addr = "fe80::1".parse().unwrap();
        let src = SocketAddr::V6(SocketAddrV6::new(ll, MDNS_PORT, 0, 7));
        // Address from the source.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]);
        let mut c = Collector::new();
        c.add(&r.finish(), Some(src)).unwrap();
        let d = &c.devices()[0];
        assert_eq!(
            d.addresses,
            [Address {
                ip: ll.into(),
                scope_id: 7
            }]
        );
        assert_eq!(d.addresses[0].to_string(), "fe80::1%7");
        assert_eq!(
            d.socket_addr(ServiceKind::Companion),
            Some("[fe80::1%7]:49153".parse().unwrap())
        );

        // Address from an AAAA record.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST)
            .txt(CL, &[])
            .aaaa(HOST, "fe80::2".parse().unwrap());
        let mut c = Collector::new();
        c.add(&r.finish(), Some(src)).unwrap();
        assert_eq!(
            c.devices()[0].socket_addr(ServiceKind::Companion),
            Some("[fe80::2%7]:49153".parse().unwrap())
        );

        // Not link-local: no scope.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST)
            .txt(CL, &[])
            .aaaa(HOST, "2001:db8::1".parse().unwrap());
        let mut c = Collector::new();
        c.add(&r.finish(), Some(src)).unwrap();
        let addr = c.devices()[0].socket_addr(ServiceKind::Companion).unwrap();
        assert_eq!(addr, "[2001:db8::1]:49153".parse().unwrap());
        let SocketAddr::V6(v6) = addr else { panic!() };
        assert_eq!(v6.scope_id(), 0);

        // Interface not known: no scope id.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]).aaaa(HOST, ll);
        let mut c = Collector::new();
        c.add(&r.finish(), None).unwrap();
        assert_eq!(c.devices()[0].addresses[0].scope_id, 0);
        assert_eq!(c.devices()[0].addresses[0].to_string(), "fe80::1");
        assert_eq!(
            c.devices()[0].socket_addr(ServiceKind::Companion),
            Some("[fe80::1]:49153".parse().unwrap())
        );

        let msg = || {
            let mut r = Response::new();
            r.srv(CL, 49153, HOST).txt(CL, &[]).aaaa(HOST, ll);
            r.finish()
        };

        // IPv4 source: no scope.
        let v4 = SocketAddr::from((Ipv4Addr::new(10, 0, 0, 9), MDNS_PORT));
        let mut c = Collector::new();
        c.add(&msg(), Some(v4)).unwrap();
        assert_eq!(c.devices()[0].addresses[0].scope_id, 0);

        // A known scope replaces 0, and 0 does not add the IP again.
        let mut c = Collector::new();
        c.add(&msg(), None).unwrap();
        c.add(&msg(), Some(src)).unwrap();
        c.add(&msg(), None).unwrap();
        assert_eq!(
            c.devices()[0].addresses,
            [Address {
                ip: ll.into(),
                scope_id: 7
            }]
        );

        // The same IP on two links: one address per link.
        let other = SocketAddr::V6(SocketAddrV6::new(ll, MDNS_PORT, 0, 9));
        let mut c = Collector::new();
        c.add(&msg(), Some(src)).unwrap();
        c.add(&msg(), Some(other)).unwrap();
        c.add(&msg(), Some(src)).unwrap();
        assert_eq!(
            c.devices()[0].addresses,
            [
                Address {
                    ip: ll.into(),
                    scope_id: 7
                },
                Address {
                    ip: ll.into(),
                    scope_id: 9
                }
            ]
        );
    }

    #[test]
    fn scope_per_address() {
        let ll_a: Ipv6Addr = "fe80::a".parse().unwrap();
        let ll_b: Ipv6Addr = "fe80::b".parse().unwrap();
        let v4 = Ipv4Addr::new(10, 0, 0, 2);
        let global: Ipv6Addr = "2001:db8::1".parse().unwrap();
        let mut c = Collector::new();
        // Each link-local address gets the scope of the packet it came in.
        let mut r = Response::new();
        r.srv(CL, 49153, HOST)
            .txt(CL, &[])
            .aaaa(HOST, ll_a)
            .a(HOST, v4);
        let src = SocketAddr::V6(SocketAddrV6::new(ll_a, MDNS_PORT, 0, 4));
        c.add(&r.finish(), Some(src)).unwrap();
        let mut r = Response::new();
        r.aaaa(HOST, ll_b).aaaa(HOST, global).a(HOST, v4);
        let src = SocketAddr::V6(SocketAddrV6::new(ll_b, MDNS_PORT, 0, 5));
        c.add(&r.finish(), Some(src)).unwrap();
        let d = &c.devices()[0];
        assert_eq!(
            d.addresses,
            [
                Address {
                    ip: v4.into(),
                    scope_id: 0
                },
                Address {
                    ip: global.into(),
                    scope_id: 0
                },
                Address {
                    ip: ll_a.into(),
                    scope_id: 4
                },
                Address {
                    ip: ll_b.into(),
                    scope_id: 5
                },
            ]
        );
        assert_eq!(
            d.socket_addr(ServiceKind::Companion),
            Some("10.0.0.2:49153".parse().unwrap())
        );
        assert_eq!(
            d.addresses[3].socket_addr(1),
            "[fe80::b%5]:1".parse().unwrap()
        );
        assert_eq!(d.addresses[0].to_string(), "10.0.0.2");

        // An IPv4 address from the source has no scope.
        let mut c = Collector::new();
        let mut r = Response::new();
        r.srv(CL, 49153, HOST).txt(CL, &[]);
        let src = SocketAddr::new(v4.into(), MDNS_PORT);
        c.add(&r.finish(), Some(src)).unwrap();
        assert_eq!(
            c.devices()[0].addresses,
            [Address {
                ip: v4.into(),
                scope_id: 0
            }]
        );
    }
}
