use crate::socket_sys::invalid;
#[cfg(target_os = "android")]
use crate::UdpProbeTarget;
use std::io;
use std::net::Ipv4Addr;

/// Return the explicit IPv4 network and its address count (including a /0).
fn subnet(cidr: &str) -> io::Result<(u32, u64)> {
    let (ip, bits) = cidr
        .split_once('/')
        .ok_or_else(|| invalid("Expected IPv4 CIDR"))?;
    let ip = ip
        .parse::<Ipv4Addr>()
        .map_err(|_| invalid("Expected IPv4 CIDR"))?;
    let bits = bits
        .parse::<u32>()
        .ok()
        .filter(|n| *n <= 32)
        .ok_or_else(|| invalid("Invalid IPv4 prefix"))?;
    let count = 1u64 << (32 - bits);
    Ok((u32::from(ip) & !((count - 1) as u32), count))
}

pub(super) fn broadcast(cidr: &str) -> io::Result<Ipv4Addr> {
    let (network, count) = subnet(cidr)?;
    if count < 4 {
        return Err(invalid("CIDR has no directed broadcast"));
    }
    Ok((network | (count - 1) as u32).into())
}

pub(super) fn sweep(cidr: &str, max_hosts: u16) -> io::Result<Vec<Ipv4Addr>> {
    if !(1..=254).contains(&max_hosts) {
        return Err(invalid("Sweep limit must be between 1 and 254"));
    }
    let (network, count) = subnet(cidr)?;
    let reserved = u64::from(count > 2);
    let first = u64::from(network) + reserved;
    Ok(
        (first..first + (count - reserved * 2).min(max_hosts.into()))
            .map(|ip| Ipv4Addr::from(ip as u32))
            .collect(),
    )
}

#[cfg(target_os = "android")]
impl UdpProbeTarget {
    pub(super) fn needs_multicast_reception(&self) -> bool {
        matches!(
            self,
            Self::SubnetBroadcast
                | Self::GlobalBroadcast
                | Self::DirectedBroadcast(_)
                | Self::Multicast(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directed_targets_and_sweep_bounds() -> io::Result<()> {
        assert_eq!(
            broadcast("192.168.5.70/26")?,
            Ipv4Addr::new(192, 168, 5, 127)
        );
        assert!(broadcast("192.168.5.0/31").is_err());
        assert_eq!(sweep("192.168.4.4/28", 254)?.len(), 14);
        assert_eq!(sweep("0.0.0.0/0", 254)?.len(), 254);
        assert_eq!(sweep("255.255.255.255/32", 1)?, vec![Ipv4Addr::BROADCAST]);
        assert_eq!(sweep("127.0.0.1/31", 2)?.len(), 2);
        for (cidr, max) in [
            ("example", 1),
            ("::1/128", 1),
            ("10.0.0.0/33", 1),
            ("10.0.0.0/8", 255),
            ("10.0.0.0/8", 0),
        ] {
            assert!(sweep(cidr, max).is_err());
        }
        Ok(())
    }
}
