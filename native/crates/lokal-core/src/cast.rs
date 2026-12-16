use anyhow::{Context, Result, anyhow};
use std::collections::HashSet;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct CastDevice {
    pub id: String,
    pub name: String,
    pub location: String,
    pub control_url: String,
}

/// Discover UPnP / DLNA MediaRenderer devices on the local network via SSDP multicast.
pub fn discover_upnp_renderers(timeout_ms: u64) -> Result<Vec<CastDevice>> {
    let sock = UdpSocket::bind("0.0.0.0:0").context("bind SSDP UDP socket")?;
    sock.set_read_timeout(Some(Duration::from_millis(250)))?;

    let msearch = concat!(
        "M-SEARCH * HTTP/1.1\r\n",
        "HOST: 239.255.255.250:1900\r\n",
        "MAN: \"ssdp:discover\"\r\n",
        "MX: 2\r\n",
        "ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n",
        "\r\n"
    );
    let _ = sock.send_to(msearch.as_bytes(), "239.255.255.250:1900");

    let mut locations = HashSet::new();
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(500, 4000));
    let mut buf = [0u8; 4096];

    while Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, _)) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                for line in text.lines() {
                    if let Some(loc) = line
                        .strip_prefix("LOCATION:")
                        .or_else(|| line.strip_prefix("Location:"))
                        .or_else(|| line.strip_prefix("location:"))
                    {
                        let u = loc.trim();
                        if u.starts_with("http://") || u.starts_with("https://") {
                            locations.insert(u.to_string());
                        }
                    }
                }
            }
            Err(_) => continue,
        }
    }

    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(3)))
        .build()
        .new_agent();

    let mut devices = Vec::new();
    for loc in locations {
        if let Ok(mut resp) = agent.get(&loc).call() {
            if let Ok(xml) = resp.body_mut().read_to_string() {
                if let Some(dev) = parse_upnp_device(&loc, &xml) {
                    devices.push(dev);
                }
            }
        }
    }
    devices.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(devices)
}

/// Cast a local track URL (served by `RemoteServer`) to a discovered UPnP/DLNA renderer.
pub fn cast_url_to_renderer(
    device: &CastDevice,
    media_url: &str,
    title: &str,
    artist: &str,
) -> Result<()> {
    let didl = format!(
        "&lt;DIDL-Lite xmlns=&quot;urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/&quot; xmlns:dc=&quot;http://purl.org/dc/elements/1.1/&quot; xmlns:upnp=&quot;urn:schemas-upnp-org:metadata-1-0/upnp/&quot;&gt;&lt;item id=&quot;1&quot; parentID=&quot;0&quot; restricted=&quot;1&quot;&gt;&lt;dc:title&gt;{}&lt;/dc:title&gt;&lt;dc:creator&gt;{}&lt;/dc:creator&gt;&lt;upnp:class&gt;object.item.audioItem.musicTrack&lt;/upnp:class&gt;&lt;res protocolInfo=&quot;http-get:*:audio/*:*&quot;&gt;{}&lt;/res&gt;&lt;/item&gt;&lt;/DIDL-Lite&gt;",
        xml_escape(title),
        xml_escape(artist),
        xml_escape(media_url)
    );

    let set_uri_body = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
<s:Body>
<u:SetAVTransportURI xmlns:u="urn:schemas-upnp-org:service:AVTransport:1">
<InstanceID>0</InstanceID>
<CurrentURI>{}</CurrentURI>
<CurrentURIMetaData>{didl}</CurrentURIMetaData>
</u:SetAVTransportURI>
</s:Body>
</s:Envelope>"#,
        xml_escape(media_url)
    );
    soap_post(
        &device.control_url,
        "\"urn:schemas-upnp-org:service:AVTransport:1#SetAVTransportURI\"",
        &set_uri_body,
    )?;

    let play_body = r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
<s:Body>
<u:Play xmlns:u="urn:schemas-upnp-org:service:AVTransport:1">
<InstanceID>0</InstanceID>
<Speed>1</Speed>
</u:Play>
</s:Body>
</s:Envelope>"#;
    soap_post(
        &device.control_url,
        "\"urn:schemas-upnp-org:service:AVTransport:1#Play\"",
        play_body,
    )
}

pub fn stop_renderer(device: &CastDevice) -> Result<()> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
<s:Body>
<u:Stop xmlns:u="urn:schemas-upnp-org:service:AVTransport:1">
<InstanceID>0</InstanceID>
</u:Stop>
</s:Body>
</s:Envelope>"#;
    soap_post(
        &device.control_url,
        "\"urn:schemas-upnp-org:service:AVTransport:1#Stop\"",
        body,
    )
}

fn soap_post(control_url: &str, soap_action: &str, xml_body: &str) -> Result<()> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(6)))
        .build()
        .new_agent();
    let resp = agent
        .post(control_url)
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", soap_action)
        .send(xml_body)
        .with_context(|| format!("UPnP SOAP call to {control_url} failed"))?;
    if resp.status().as_u16() >= 400 {
        return Err(anyhow!("UPnP device rejected command ({})", resp.status()));
    }
    Ok(())
}

pub fn parse_upnp_device(location: &str, xml: &str) -> Option<CastDevice> {
    let friendly = extract_tag(xml, "friendlyName").unwrap_or_else(|| "DLNA Renderer".into());
    let av_idx = xml.find("AVTransport:1")?;
    let after = &xml[av_idx..];
    let control = extract_tag(after, "controlURL")?;
    let control_url = resolve_relative_url(location, &control);
    Some(CastDevice {
        id: location.to_string(),
        name: friendly,
        location: location.to_string(),
        control_url,
    })
}

fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)?;
    Some(xml[s..s + e].trim().to_string())
}

fn resolve_relative_url(base: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    let origin = if let Some(scheme_end) = base.find("://") {
        let rest = &base[scheme_end + 3..];
        let host_end = rest.find('/').unwrap_or(rest.len());
        &base[..scheme_end + 3 + host_end]
    } else {
        base
    };
    if rel.starts_with('/') {
        format!("{origin}{rel}")
    } else {
        format!("{origin}/{rel}")
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
