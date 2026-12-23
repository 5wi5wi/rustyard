pub const TRIES_PER_REQUEST: u32 = 5;
pub const TRIES_PER_DAY: u32 = 40;
pub const NEW_PER_DAY: u32 = 5;
pub const MOST_PENDING: u32 = 2_000;
pub const MISSES_PER_DAY: u32 = 5_000;
pub const MAX_BODY: usize = 1024;

// EXTERNAL: One IPv6 user usually holds a whole /64.
pub fn network(ip: Option<&str>) -> String {
    let Some(ip) = ip else { return "unknown".into() };
    match ip.parse::<std::net::Ipv6Addr>() {
        Ok(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
        Err(_) => ip.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_is_the_ipv4_or_the_ipv6_64() {
        assert_eq!(network(Some("203.0.113.9")), "203.0.113.9");
        assert_eq!(network(Some("2001:db8:1:2:3:4:5:6")), "2001:db8:1:2::/64");
        assert_eq!(network(Some("2001:0DB8:0001:0002::1")), "2001:db8:1:2::/64");
        assert_eq!(network(Some("::ffff:203.0.113.9")), "203.0.113.9");
        assert_eq!(network(None), "unknown");
    }
}
