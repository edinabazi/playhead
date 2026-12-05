//! AirPlay discovery (mDNS/DNS-SD for `_airplay._tcp.local`) and HTTP media playback control.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};

use crate::error::{CoreError, Result};
use crate::http_client::{self, HttpRequest};

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirPlayDevice {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
}

impl AirPlayDevice {
    pub fn base_url(&self) -> String {
        format!("http://{}:{}", self.host, self.port)
    }
}

/// Sends a standard mDNS PTR query for `_airplay._tcp.local` and parses responding receivers.
pub fn discover(timeout: Duration) -> Vec<AirPlayDevice> {
    let Ok(socket) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
        return Vec::new();
    };
    let _ = socket.set_reuse_address(true);
    let _ = socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into());
    let _ = socket.set_read_timeout(Some(Duration::from_millis(200)));

    let query = build_mdns_ptr_query("_airplay._tcp.local");
    let dest = SocketAddrV4::new(MDNS_ADDR, MDNS_PORT).into();
    let _ = socket.send_to(&query, &dest);

    let mut srvs: HashMap<String, (String, u16)> = HashMap::new();
    let mut addrs: HashMap<String, Ipv4Addr> = HashMap::new();
    let mut txts: HashMap<String, HashMap<String, String>> = HashMap::new();
    let deadline = Instant::now() + timeout;
    let mut buf = [std::mem::MaybeUninit::<u8>::uninit(); 4096];

    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((n, peer)) => {
                let bytes: Vec<u8> = buf[..n]
                    .iter()
                    .map(|b| unsafe { b.assume_init() })
                    .collect();
                let peer_ip = peer.as_socket_ipv4().map(|a| *a.ip());
                parse_mdns_response(&bytes, peer_ip, &mut srvs, &mut addrs, &mut txts);
            }
            Err(_) => continue,
        }
    }

    let local_ips = local_ipv4_addrs();
    let mut grouped: HashMap<String, (u8, AirPlayDevice)> = HashMap::new();
    let mut devices = Vec::new();
    for (instance, (target_host, port)) in srvs {
        if let Some(ip) = addrs.get(&target_host) {
            if ip.is_loopback() || local_ips.contains(ip) {
                continue;
            }
        }
        let host = addrs
            .get(&target_host)
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| target_host.trim_end_matches('.').to_string());
        let txt = txts.get(&instance);
        let default_name = instance
            .split("._airplay._tcp")
            .next()
            .unwrap_or(&instance)
            .to_string();
        let group_id = txt.and_then(|t| t.get("gid")).filter(|s| !s.is_empty());
        let group_name = txt.and_then(|t| t.get("gpn")).filter(|s| !s.is_empty());
        let member_rank = txt
            .and_then(|t| t.get("pgmid"))
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(1);
        let device = AirPlayDevice {
            id: format!("airplay:{host}:{port}"),
            name: group_name.cloned().unwrap_or(default_name),
            host,
            port,
        };
        if let Some(gid) = group_id {
            let replace = grouped
                .get(gid)
                .is_none_or(|(prev_rank, _)| member_rank < *prev_rank);
            if replace {
                grouped.insert(gid.clone(), (member_rank, device));
            }
        } else {
            devices.push(device);
        }
    }
    devices.extend(grouped.into_values().map(|(_, d)| d));
    devices.sort_by_key(|a| a.name.to_lowercase());
    devices
}

/// Best-effort set of this machine's own IPv4 addresses so AirPlay Receiver never shows itself.
fn local_ipv4_addrs() -> HashSet<Ipv4Addr> {
    let mut set = HashSet::new();
    set.insert(Ipv4Addr::LOCALHOST);
    for target in ["224.0.0.251:5353", "1.1.1.1:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    if let IpAddr::V4(v4) = addr.ip() {
                        set.insert(v4);
                    }
                }
            }
        }
    }
    set
}

/// Starts playback of `media_url` on an AirPlay HTTP receiver.
pub fn play_url(device: &AirPlayDevice, media_url: &str, start_position_fraction: f64) -> Result<()> {
    let body = format!(
        "Content-Location: {media_url}\nStart-Position: {:.6}\n",
        start_position_fraction.clamp(0.0, 1.0)
    );
    let req = HttpRequest::post(format!("{}/play", device.base_url()), body.into_bytes())
        .header("Content-Type", "text/parameters")
        .timeout(Duration::from_secs(5));
    let resp = http_client::send(&req)?;
    if resp.status >= 400 {
        return Err(CoreError::Other(format!(
            "AirPlay /play failed with HTTP {}",
            resp.status
        )));
    }
    Ok(())
}

pub fn set_rate(device: &AirPlayDevice, playing: bool) -> Result<()> {
    let value = if playing { "1.000000" } else { "0.000000" };
    let req = HttpRequest::post(
        format!("{}/rate?value={value}", device.base_url()),
        Vec::new(),
    )
    .timeout(Duration::from_secs(5));
    let resp = http_client::send(&req)?;
    if resp.status >= 400 {
        return Err(CoreError::Other(format!(
            "AirPlay /rate failed with HTTP {}",
            resp.status
        )));
    }
    Ok(())
}

pub fn scrub(device: &AirPlayDevice, seconds: f64) -> Result<()> {
    let req = HttpRequest::post(
        format!("{}/scrub?position={:.3}", device.base_url(), seconds.max(0.0)),
        Vec::new(),
    )
    .timeout(Duration::from_secs(5));
    let resp = http_client::send(&req)?;
    if resp.status >= 400 {
        return Err(CoreError::Other(format!(
            "AirPlay /scrub failed with HTTP {}",
            resp.status
        )));
    }
    Ok(())
}

pub fn stop(device: &AirPlayDevice) -> Result<()> {
    let req = HttpRequest::post(format!("{}/stop", device.base_url()), Vec::new())
        .timeout(Duration::from_secs(5));
    let _ = http_client::send(&req);
    Ok(())
}

pub fn set_volume(device: &AirPlayDevice, volume_0_to_1: f64) -> Result<()> {
    let req = HttpRequest::post(
        format!(
            "{}/volume?value={:.3}",
            device.base_url(),
            volume_0_to_1.clamp(0.0, 1.0)
        ),
        Vec::new(),
    )
    .timeout(Duration::from_secs(5));
    let _ = http_client::send(&req);
    Ok(())
}

/// Encodes a standard RFC 6762 mDNS PTR query packet for `service` (e.g. `_airplay._tcp.local`).
pub fn build_mdns_ptr_query(service: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);
    // Header: ID=0, Flags=0, QDCOUNT=1, ANCOUNT=0, NSCOUNT=0, ARCOUNT=0
    pkt.extend_from_slice(&[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    for label in service.split('.').filter(|s| !s.is_empty()) {
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0);
    // QTYPE = PTR (12), QCLASS = IN (1)
    pkt.extend_from_slice(&12u16.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes());
    pkt
}

/// Parses SRV (type 33), TXT (type 16), and A (type 1) records from an mDNS response packet.
pub fn parse_mdns_response(
    pkt: &[u8],
    peer_ip: Option<Ipv4Addr>,
    srvs: &mut HashMap<String, (String, u16)>,
    addrs: &mut HashMap<String, Ipv4Addr>,
    txts: &mut HashMap<String, HashMap<String, String>>,
) {
    if pkt.len() < 12 {
        return;
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let nscount = u16::from_be_bytes([pkt[8], pkt[9]]) as usize;
    let arcount = u16::from_be_bytes([pkt[10], pkt[11]]) as usize;
    let mut pos = 12usize;

    for _ in 0..qdcount {
        let Some((_, next)) = read_dns_name(pkt, pos) else {
            return;
        };
        pos = next + 4;
        if pos > pkt.len() {
            return;
        }
    }

    for _ in 0..(ancount + nscount + arcount) {
        let Some((name, next)) = read_dns_name(pkt, pos) else {
            return;
        };
        if next + 10 > pkt.len() {
            return;
        }
        let rtype = u16::from_be_bytes([pkt[next], pkt[next + 1]]);
        let rdlength = u16::from_be_bytes([pkt[next + 8], pkt[next + 9]]) as usize;
        let rdata_start = next + 10;
        let rdata_end = rdata_start + rdlength;
        if rdata_end > pkt.len() {
            return;
        }
        if rtype == 33 && rdlength >= 6 {
            // SRV: priority(2), weight(2), port(2), target(name)
            let port = u16::from_be_bytes([pkt[rdata_start + 4], pkt[rdata_start + 5]]);
            if let Some((target, _)) = read_dns_name(pkt, rdata_start + 6) {
                if name.to_ascii_lowercase().contains("_airplay._tcp") {
                    if let Some(ip) = peer_ip {
                        addrs.entry(target.clone()).or_insert(ip);
                    }
                    srvs.insert(name, (target, port));
                }
            }
        } else if rtype == 16 && name.to_ascii_lowercase().contains("_airplay._tcp") {
            let entry = txts.entry(name).or_default();
            let mut cursor = rdata_start;
            while cursor < rdata_end {
                let len = usize::from(pkt[cursor]);
                cursor += 1;
                if cursor + len > rdata_end {
                    break;
                }
                let kv = String::from_utf8_lossy(&pkt[cursor..cursor + len]);
                if let Some((k, v)) = kv.split_once('=') {
                    entry.insert(k.to_ascii_lowercase(), v.to_string());
                }
                cursor += len;
            }
        } else if rtype == 1 && rdlength == 4 {
            let ip = Ipv4Addr::new(
                pkt[rdata_start],
                pkt[rdata_start + 1],
                pkt[rdata_start + 2],
                pkt[rdata_start + 3],
            );
            addrs.insert(name, ip);
        }
        pos = rdata_end;
    }
}

fn read_dns_name(pkt: &[u8], mut offset: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut end_offset = None;
    let mut jumps = 0usize;
    loop {
        if offset >= pkt.len() || jumps > 16 {
            return None;
        }
        let len = pkt[offset];
        if len == 0 {
            let final_pos = end_offset.unwrap_or(offset + 1);
            return Some((labels.join("."), final_pos));
        }
        if (len & 0xC0) == 0xC0 {
            if offset + 1 >= pkt.len() {
                return None;
            }
            if end_offset.is_none() {
                end_offset = Some(offset + 2);
            }
            let ptr = (usize::from(len & 0x3F) << 8) | usize::from(pkt[offset + 1]);
            offset = ptr;
            jumps += 1;
            continue;
        }
        let start = offset + 1;
        let end = start + usize::from(len);
        if end > pkt.len() {
            return None;
        }
        labels.push(String::from_utf8_lossy(&pkt[start..end]).into_owned());
        offset = end;
    }
}
