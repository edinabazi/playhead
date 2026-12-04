//! DLNA / UPnP MediaRenderer discovery (SSDP) and playback control (AVTransport + RenderingControl).

use std::collections::HashSet;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};
use url::Url;

use crate::error::{CoreError, Result};
use crate::http_client::{self, HttpRequest};

const SSDP_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;
const AV_TRANSPORT: &str = "urn:schemas-upnp-org:service:AVTransport:1";
const RENDERING_CONTROL: &str = "urn:schemas-upnp-org:service:RenderingControl:1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DlnaDevice {
    pub id: String,
    pub name: String,
    pub host: String,
    pub location: String,
    pub av_transport_url: String,
    pub rendering_control_url: Option<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DlnaPosition {
    pub position_seconds: f64,
    pub duration_seconds: f64,
}

/// Sends an SSDP M-SEARCH multicast probe for UPnP MediaRenderers and fetches their descriptions.
pub fn discover(timeout: Duration) -> Vec<DlnaDevice> {
    let Ok(socket) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
        return Vec::new();
    };
    let _ = socket.set_reuse_address(true);
    let _ = socket.bind(&SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0).into());
    let _ = socket.set_read_timeout(Some(Duration::from_millis(200)));

    let probe = format!(
        "M-SEARCH * HTTP/1.1\r\n\
         HOST: {SSDP_ADDR}:{SSDP_PORT}\r\n\
         MAN: \"ssdp:discover\"\r\n\
         MX: 2\r\n\
         ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n"
    );
    let dest = SocketAddrV4::new(SSDP_ADDR, SSDP_PORT).into();
    let _ = socket.send_to(probe.as_bytes(), &dest);

    let mut locations = HashSet::new();
    let deadline = Instant::now() + timeout;
    let mut buf = [std::mem::MaybeUninit::<u8>::uninit(); 4096];
    while Instant::now() < deadline {
        match socket.recv_from(&mut buf) {
            Ok((n, _)) => {
                // SAFETY: `recv_from` initialized the first `n` bytes.
                let bytes: Vec<u8> = buf[..n]
                    .iter()
                    .map(|b| unsafe { b.assume_init() })
                    .collect();
                let text = String::from_utf8_lossy(&bytes);
                if let Some(loc) = extract_ssdp_location(&text) {
                    locations.insert(loc);
                }
            }
            Err(_) => continue,
        }
    }

    let mut devices = Vec::new();
    for location in locations {
        if let Ok(device) = fetch_device_description(&location) {
            devices.push(device);
        }
    }
    devices.sort_by_key(|a| a.name.to_lowercase());
    devices
}

pub fn extract_ssdp_location(packet: &str) -> Option<String> {
    for line in packet.lines() {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("location") {
                let loc = value.trim();
                if !loc.is_empty() {
                    return Some(loc.to_string());
                }
            }
        }
    }
    None
}

/// Fetches and parses a UPnP MediaRenderer XML description document at `location`.
pub fn fetch_device_description(location: &str) -> Result<DlnaDevice> {
    let resp = http_client::send(&HttpRequest::get(location).timeout(Duration::from_secs(5)))?;
    if resp.status >= 400 {
        return Err(CoreError::Other(format!(
            "DLNA description failed with HTTP {}",
            resp.status
        )));
    }
    parse_device_description(location, &resp.text())
}

pub fn parse_device_description(location: &str, xml: &str) -> Result<DlnaDevice> {
    let base = Url::parse(location)
        .map_err(|e| CoreError::Other(format!("Invalid DLNA location URL: {e}")))?;
    let doc = roxmltree::Document::parse(xml)
        .map_err(|e| CoreError::Other(format!("Invalid DLNA XML: {e}")))?;

    let friendly_name = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "friendlyName")
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("DLNA Speaker")
        .to_string();
    let udn = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "UDN")
        .and_then(|n| n.text())
        .map(str::trim)
        .unwrap_or(location)
        .to_string();

    let mut av_transport_url = None;
    let mut rendering_control_url = None;
    for service in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "service")
    {
        let stype = service
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "serviceType")
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim();
        let ctrl = service
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "controlURL")
            .and_then(|n| n.text())
            .map(str::trim)
            .and_then(|rel| base.join(rel).ok())
            .map(|u| u.to_string());
        if stype.contains("AVTransport") {
            av_transport_url = ctrl;
        } else if stype.contains("RenderingControl") {
            rendering_control_url = ctrl;
        }
    }

    let av_transport_url = av_transport_url
        .ok_or_else(|| CoreError::Unsupported("UPnP device has no AVTransport service".into()))?;
    let host = base.host_str().unwrap_or("127.0.0.1").to_string();

    Ok(DlnaDevice {
        id: format!("dlna:{udn}"),
        name: friendly_name,
        host,
        location: location.to_string(),
        av_transport_url,
        rendering_control_url,
    })
}

pub fn set_av_transport_uri(
    device: &DlnaDevice,
    media_url: &str,
    mime: &str,
    title: &str,
    artist: &str,
    album: &str,
) -> Result<()> {
    let didl = format!(
        r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/"><item id="0" parentID="-1" restricted="1"><dc:title>{}</dc:title><dc:creator>{}</dc:creator><upnp:album>{}</upnp:album><upnp:class>object.item.audioItem.musicTrack</upnp:class><res protocolInfo="http-get:*:{mime}:*">{}</res></item></DIDL-Lite>"#,
        xml_escape(title),
        xml_escape(artist),
        xml_escape(album),
        xml_escape(media_url),
    );
    let body = format!(
        "<u:SetAVTransportURI xmlns:u=\"{AV_TRANSPORT}\">\
         <InstanceID>0</InstanceID>\
         <CurrentURI>{}</CurrentURI>\
         <CurrentURIMetaData>{}</CurrentURIMetaData>\
         </u:SetAVTransportURI>",
        xml_escape(media_url),
        xml_escape(&didl),
    );
    soap_call(&device.av_transport_url, AV_TRANSPORT, "SetAVTransportURI", &body)?;
    Ok(())
}

pub fn play(device: &DlnaDevice) -> Result<()> {
    let body = format!(
        "<u:Play xmlns:u=\"{AV_TRANSPORT}\"><InstanceID>0</InstanceID><Speed>1</Speed></u:Play>"
    );
    soap_call(&device.av_transport_url, AV_TRANSPORT, "Play", &body)?;
    Ok(())
}

pub fn pause(device: &DlnaDevice) -> Result<()> {
    let body = format!("<u:Pause xmlns:u=\"{AV_TRANSPORT}\"><InstanceID>0</InstanceID></u:Pause>");
    soap_call(&device.av_transport_url, AV_TRANSPORT, "Pause", &body)?;
    Ok(())
}

pub fn stop(device: &DlnaDevice) -> Result<()> {
    let body = format!("<u:Stop xmlns:u=\"{AV_TRANSPORT}\"><InstanceID>0</InstanceID></u:Stop>");
    soap_call(&device.av_transport_url, AV_TRANSPORT, "Stop", &body)?;
    Ok(())
}

pub fn seek(device: &DlnaDevice, seconds: f64) -> Result<()> {
    let target = format_hms(seconds);
    let body = format!(
        "<u:Seek xmlns:u=\"{AV_TRANSPORT}\">\
         <InstanceID>0</InstanceID>\
         <Unit>REL_TIME</Unit>\
         <Target>{target}</Target>\
         </u:Seek>"
    );
    soap_call(&device.av_transport_url, AV_TRANSPORT, "Seek", &body)?;
    Ok(())
}

pub fn set_volume(device: &DlnaDevice, volume_0_to_1: f64) -> Result<()> {
    let Some(ctrl) = &device.rendering_control_url else {
        return Ok(());
    };
    let level = (volume_0_to_1.clamp(0.0, 1.0) * 100.0).round() as u32;
    let body = format!(
        "<u:SetVolume xmlns:u=\"{RENDERING_CONTROL}\">\
         <InstanceID>0</InstanceID>\
         <Channel>Master</Channel>\
         <DesiredVolume>{level}</DesiredVolume>\
         </u:SetVolume>"
    );
    soap_call(ctrl, RENDERING_CONTROL, "SetVolume", &body)?;
    Ok(())
}

pub fn set_mute(device: &DlnaDevice, muted: bool) -> Result<()> {
    let Some(ctrl) = &device.rendering_control_url else {
        return Ok(());
    };
    let flag = if muted { "1" } else { "0" };
    let body = format!(
        "<u:SetMute xmlns:u=\"{RENDERING_CONTROL}\">\
         <InstanceID>0</InstanceID>\
         <Channel>Master</Channel>\
         <DesiredMute>{flag}</DesiredMute>\
         </u:SetMute>"
    );
    soap_call(ctrl, RENDERING_CONTROL, "SetMute", &body)?;
    Ok(())
}

pub fn get_position_info(device: &DlnaDevice) -> Result<DlnaPosition> {
    let body = format!(
        "<u:GetPositionInfo xmlns:u=\"{AV_TRANSPORT}\"><InstanceID>0</InstanceID></u:GetPositionInfo>"
    );
    let resp_xml = soap_call(&device.av_transport_url, AV_TRANSPORT, "GetPositionInfo", &body)?;
    let doc = roxmltree::Document::parse(&resp_xml)
        .map_err(|e| CoreError::Other(format!("Invalid GetPositionInfo XML: {e}")))?;
    let rel_time = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "RelTime")
        .and_then(|n| n.text())
        .and_then(parse_hms)
        .unwrap_or(0.0);
    let duration = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "TrackDuration")
        .and_then(|n| n.text())
        .and_then(parse_hms)
        .unwrap_or(0.0);
    Ok(DlnaPosition {
        position_seconds: rel_time,
        duration_seconds: duration,
    })
}

fn soap_call(control_url: &str, service: &str, action: &str, inner_xml: &str) -> Result<String> {
    let envelope = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body>{inner_xml}</s:Body></s:Envelope>"#
    );
    let req = HttpRequest::post(control_url, envelope.into_bytes())
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", format!("\"{service}#{action}\""))
        .timeout(Duration::from_secs(5));
    let resp = http_client::send(&req)?;
    if resp.status >= 400 {
        return Err(CoreError::Other(format!(
            "DLNA {action} failed with HTTP {}",
            resp.status
        )));
    }
    Ok(resp.text())
}

pub fn format_hms(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

pub fn parse_hms(text: &str) -> Option<f64> {
    let mut parts = text.trim().split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
