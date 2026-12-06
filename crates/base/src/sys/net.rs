//! The addresses that this Mac has in the networks it is in.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A network that an interface of this Mac is on: its address there and how many of the first bits are those of the network (its mask).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Net {
    pub addr: IpAddr,
    pub prefix: u8,
}
impl Net {
    /// "192.168.1.5/24".
    pub fn parse(s: &str) -> Option<Net> {
        let (a, p) = s.split_once('/')?;
        let addr: IpAddr = a.trim().parse().ok()?;
        let prefix: u8 = p.trim().parse().ok()?;
        (prefix <= if addr.is_ipv4() { 32 } else { 128 }).then_some(Net { addr, prefix })
    }
    /// The address is on this network.
    pub fn has(&self, a: &IpAddr) -> bool {
        match (self.addr, a.to_canonical()) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let m = u32::MAX.checked_shl(32 - self.prefix.min(32) as u32).unwrap_or(0);
                u32::from(n) & m == u32::from(a) & m
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let m = u128::MAX.checked_shl(128 - self.prefix.min(128) as u32).unwrap_or(0);
                u128::from(n) & m == u128::from(a) & m
            }
            _ => false,
        }
    }
}
/// A peer is near when it is on a network that one of these is on, and on no other: neither on one that a router or a tunnel joins to it, nor anywhere
/// because its address is of a kind that is private.
pub fn near_in(a: &IpAddr, nets: &[Net]) -> bool {
    let a = a.to_canonical();
    let odd = match a {
        IpAddr::V4(x) => x.is_unspecified() || x.is_broadcast() || x.is_multicast(),
        IpAddr::V6(x) => x.is_unspecified() || x.is_multicast(),
    };
    !odd && nets.iter().any(|n| n.has(&a))
}
/// A peer on a network of this Mac's own (`nets`).
pub fn is_near(a: &IpAddr) -> bool {
    near_in(a, &nets())
}
/// How long what the interfaces say is taken as it is (every packet of a stranger asks).
const FRESH: Duration = Duration::from_secs(1);
/// The networks in which a peer is near: this Mac itself, and those of its wires and radio (Ethernet, Wi-Fi), each with its mask. Not a tunnel (a VPN), not a
/// bridge, not the links of AirDrop, and nothing that a router joins to them.
pub fn nets() -> Vec<Net> {
    static SEEN: Mutex<Option<(Instant, Vec<Net>)>> = Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = g.as_ref()
        && at.elapsed() < FRESH
    {
        return v.clone();
    }
    let v = own(&all());
    *g = Some((Instant::now(), v.clone()));
    v
}
/// Of the addresses of the interfaces, those whose networks are near.
fn own(all: &[(String, IpAddr, IpAddr)]) -> Vec<Net> {
    let mut v = vec![];
    for (name, a, mask) in all {
        let looped = name.starts_with("lo") && a.is_loopback();
        let prefix = ones(mask);
        let fits = match a {
            // (a mask of fewer bits is no network of a wire: it would take in the world)
            IpAddr::V4(_) => prefix >= 8,
            // (the links of IPv6 have the same network on every interface; nothing listens on IPv6)
            IpAddr::V6(x) => prefix >= 32 && !x.is_unicast_link_local(),
        };
        let n = Net { addr: *a, prefix };
        if (looped || wire(name) && !a.is_loopback()) && fits && !v.contains(&n) {
            v.push(n)
        }
    }
    v
}
/// en0, en5: Ethernet and Wi-Fi; utun, awdl, llw, bridge, ap and the others are none of them.
fn wire(name: &str) -> bool {
    name.strip_prefix("en").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}
fn ones(mask: &IpAddr) -> u8 {
    match mask {
        IpAddr::V4(m) => u32::from(*m).leading_ones() as u8,
        IpAddr::V6(m) => u128::from(*m).leading_ones() as u8,
    }
}
/// IPv4 addresses of wires and radio, where it is listened (no tunnel, nothing that was not asked for, nothing of the open Internet).
pub fn near() -> Vec<Ipv4Addr> {
    let mut v = vec![];
    for n in nets() {
        if let IpAddr::V4(x) = n.addr
            && !x.is_loopback()
            && !v.contains(&x)
        {
            v.push(x)
        }
    }
    v
}
/// Name, address and mask of every interface that runs.
fn all() -> Vec<(String, IpAddr, IpAddr)> {
    let mut out = vec![];
    // SAFETY: the list is read while it is there, and let go once; every address is read as its family says, a mask as that of its address.
    unsafe {
        let mut l: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut l) != 0 {
            return out;
        }
        let mut p = l;
        while !p.is_null() {
            let i = &*p;
            p = i.ifa_next;
            if i.ifa_addr.is_null() || i.ifa_name.is_null() || i.ifa_flags & libc::IFF_RUNNING as u32 == 0 {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy().into_owned();
            let mask = !i.ifa_netmask.is_null();
            match (*i.ifa_addr).sa_family as i32 {
                libc::AF_INET => {
                    let v4 = |s: *const libc::sockaddr| Ipv4Addr::from((*s.cast::<libc::sockaddr_in>()).sin_addr.s_addr.to_ne_bytes());
                    out.push((name, IpAddr::V4(v4(i.ifa_addr)), IpAddr::V4(if mask { v4(i.ifa_netmask) } else { Ipv4Addr::BROADCAST })))
                }
                libc::AF_INET6 => {
                    let v6 = |s: *const libc::sockaddr| Ipv6Addr::from((*s.cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr);
                    out.push((
                        name,
                        IpAddr::V6(v6(i.ifa_addr)),
                        IpAddr::V6(if mask { v6(i.ifa_netmask) } else { Ipv6Addr::from(u128::MAX) }),
                    ))
                }
                _ => {}
            }
        }
        libc::freeifaddrs(l)
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }
    /// What the interfaces say, as `getifaddrs` gives it: name, address, mask.
    fn said(v: &[(&str, &str, &str)]) -> Vec<(String, IpAddr, IpAddr)> {
        v.iter().map(|(n, a, m)| (n.to_string(), ip(a), ip(m))).collect()
    }
    #[test]
    fn near_is_a_network_of_this_mac() {
        let mac = own(&said(&[
            ("lo0", "127.0.0.1", "255.0.0.0"),
            ("lo0", "::1", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("en0", "192.168.110.23", "255.255.255.0"),
            ("en0", "fe80::1c2b:3a4d:5e6f:7081", "ffff:ffff:ffff:ffff::"),
            ("en0", "fd12:3456:789a:1::23", "ffff:ffff:ffff:ffff::"),
            ("en5", "169.254.12.7", "255.255.0.0"),
            // a VPN, a bridge of Internet sharing, the links of AirDrop: none of them
            ("utun3", "10.8.0.2", "255.255.255.0"),
            ("bridge100", "192.168.2.1", "255.255.255.0"),
            ("awdl0", "fe80::aa:bb", "ffff:ffff:ffff:ffff::"),
            // a mask that takes in the world
            ("en7", "10.1.2.3", "0.0.0.0"),
        ]));
        for a in [
            "127.0.0.1",
            "127.3.4.5",
            "::1",
            "192.168.110.1",
            "192.168.110.254",
            "fd12:3456:789a:1::99",
            "169.254.200.1",
            "::ffff:192.168.110.9",
        ] {
            assert!(near_in(&ip(a), &mac), "{a} is on a network of this Mac: {mac:?}")
        }
        // private addresses of networks that a router or a tunnel joins, the open Internet, and what no peer can be
        for a in [
            "192.168.111.5",
            "10.250.250.250",
            "10.8.0.7",
            "172.16.0.1",
            "192.168.2.5",
            "100.64.0.1",
            "8.8.8.8",
            "fd12:3456:789a:2::1",
            "fe80::99",
            "fd00::1",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.1",
            "::",
        ] {
            assert!(!near_in(&ip(a), &mac), "{a} is on no network of this Mac, and is taken as near")
        }
        let none = own(&said(&[("en0", "10.0.0.5", "255.255.255.0")]));
        assert!(!near_in(&ip("127.0.0.1"), &none) && near_in(&ip("10.0.0.200"), &none) && !near_in(&ip("10.0.1.1"), &none));
        assert_eq!(Net::parse("10.0.0.0/8").map(|n| n.has(&ip("10.250.0.1"))), Some(true));
        assert_eq!(Net::parse("10.0.0.0/33"), None);
    }
    #[test]
    fn this_mac_is_near_itself() {
        let n = nets();
        assert!(is_near(&ip("127.0.0.1")), "{n:?}");
        assert!(near().iter().all(|a| is_near(&IpAddr::V4(*a)) && !a.is_loopback()));
        assert!(all().iter().any(|x| x.1.is_loopback()), "this Mac has itself")
    }
}
