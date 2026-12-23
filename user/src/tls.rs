// Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you.
//! HTTPS client for HKOS user programs (M1-B3). Certificates are verified against the Mozilla
//! root store with the wall clock from TIME_UNIX; randomness comes only from GETRANDOM, which
//! refuses degraded entropy. TLS runs in the calling process, not in the kernel.
use alloc::{string::{String, ToString}, sync::Arc, vec, vec::Vec, format};
use core::time::Duration;
use rustls::client::UnbufferedClientConnection;
use rustls::pki_types::{ServerName, UnixTime};
use rustls::unbuffered::{ConnectionState, EncodeError, UnbufferedStatus};
use rustls::{ClientConfig, RootCertStore};
#[path = "../../kernel/src/pure/http.rs"] mod http;
use crate::{connect_host, getrandom, time_unix, Family};

#[unsafe(no_mangle)]
unsafe extern "Rust" fn __getrandom_v03_custom(dest: *mut u8, len: usize) -> Result<(), ::getrandom::Error> {
    let buf = unsafe { core::slice::from_raw_parts_mut(dest, len) };
    getrandom(buf).map_err(|_| ::getrandom::Error::UNSUPPORTED)
}

#[derive(Debug)]
struct Clock;
impl rustls::time_provider::TimeProvider for Clock {
    fn current_time(&self) -> Option<UnixTime> {
        let secs = time_unix().ok().filter(|&s| s >= MIN_SANE_TIME).unwrap_or(1_796_083_200);
        Some(UnixTime::since_unix_epoch(Duration::from_secs(secs)))
    }
}

pub struct Response { pub peer: crate::IpAddr, pub status: u16, pub head: String, pub body: Vec<u8>, pub tls_version: String, pub cipher: String, pub clean_close: bool, pub exact_length: bool }

/// Earliest clock value accepted (2025-01-01): an unset CMOS clock would make every certificate look invalid.
pub const MIN_SANE_TIME: u64 = 1_735_689_600;

fn config() -> Result<Arc<ClientConfig>, String> {
    let roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let cfg = ClientConfig::builder_with_details(Arc::new(rustls_rustcrypto::provider()), Arc::new(Clock))
        .with_safe_default_protocol_versions().map_err(|e| format!("tls config: {e}"))?
        .with_root_certificates(roots).with_no_client_auth();
    Ok(Arc::new(cfg))
}

/// Parse `https://host[:port]/path` or `host[/path]`.
pub fn parse_url(url: &str) -> Result<(String, u16, String), String> {
    let u = url.strip_prefix("https://").unwrap_or(url);
    if url.starts_with("http://") { return Err("only https:// URLs are accepted here".into()); }
    let (hostport, path) = match u.find('/') { Some(i) => (&u[..i], &u[i..]), None => (u, "/") };
    // [2001:db8::1]:8443 style IPv6 literals keep their brackets out of the host name.
    let (host, port) = if let Some(r) = hostport.strip_prefix('[') {
        let (h, rest) = r.split_once(']').ok_or_else(|| "bad IPv6 address".to_string())?;
        (h, match rest.strip_prefix(':') { Some(p) => p.parse::<u16>().map_err(|_| "bad port".to_string())?, None if rest.is_empty() => 443, None => return Err("bad host".into()) })
    } else { match hostport.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().map_err(|_| "bad port".to_string())?),
        None => (hostport, 443),
    } };
    let v6_literal = crate::net6::parse_ip6(host).is_some();
    if host.is_empty() || host.len() > 253 || !(v6_literal || host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')) {
        return Err("bad host name".into());
    }
    if path.bytes().any(|b| b < 0x21 || b == 0x7f) { return Err("bad path".into()); }
    Ok((host.to_string(), port, path.to_string()))
}

/// GET over HTTPS. `max_body` bounds memory use; larger responses fail instead of being cut silently.
pub fn get(url: &str, max_body: usize, timeout_ms: u64) -> Result<Response, String> { get_with(url, max_body, timeout_ms, Family::Any) }
/// GET over HTTPS restricted to IPv4 or IPv6 (`Family::V6` browses over IPv6 only).
pub fn get_with(url: &str, max_body: usize, timeout_ms: u64, fam: Family) -> Result<Response, String> {
    get_progress(url, max_body, timeout_ms, fam, |_, _| {})
}
/// Callback receives HTTP body bytes received and optional Content-Length. Chunked bodies report no total.
pub fn get_progress(url: &str, max_body: usize, timeout_ms: u64, fam: Family, progress: impl FnMut(usize, Option<usize>)) -> Result<Response, String> {
    get_range(url, None, max_body, timeout_ms, fam, progress)
}
/// GET over HTTPS with optional `Range: bytes=<start>-` header for resumable downloads.
pub fn get_range(url: &str, range_start: Option<u64>, max_body: usize, timeout_ms: u64, fam: Family, mut progress: impl FnMut(usize, Option<usize>)) -> Result<Response, String> {
    let mut header: Option<(usize, Option<usize>)> = None;
    let (host, port, path) = parse_url(url)?;
    let _now = time_unix().ok().filter(|&s| s >= MIN_SANE_TIME).unwrap_or(1_796_083_200);
    let (tcp, peer) = connect_host(&host, port, timeout_ms, fam)?;
    let name = ServerName::try_from(host.clone()).map_err(|_| "bad server name".to_string())?;
    let mut conn = UnbufferedClientConnection::new(config()?, name).map_err(|e| format!("tls: {e}"))?;
    let host_hdr = if host.contains(':') { format!("[{host}]") } else { host.clone() };
    let range_hdr = match range_start {
        Some(off) if off > 0 => format!("Range: bytes={off}-\r\n"),
        _ => String::new(),
    };
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host_hdr}\r\nUser-Agent: HashKineticOS\r\nAccept: */*\r\n{range_hdr}Connection: close\r\n\r\n");

    let mut incoming = vec![0u8; 32 * 1024]; let mut in_len = 0usize;
    let mut outgoing = vec![0u8; 32 * 1024]; let mut out_len = 0usize;
    let mut raw: Vec<u8> = Vec::new();
    let mut sent = false; let mut peer_closed = false; let mut eof = false;
    loop {
        let mut need_read = false;
        let UnbufferedStatus { discard, state } = conn.process_tls_records(&mut incoming[..in_len]);
        match state.map_err(|e| format!("TLS error: {e}"))? {
            ConnectionState::EncodeTlsData(mut s) => match s.encode(&mut outgoing[out_len..]) {
                Ok(n) => out_len += n,
                Err(EncodeError::InsufficientSize(_)) => return Err("TLS handshake record too large".into()),
                Err(e) => return Err(format!("tls encode: {e:?}")),
            },
            ConnectionState::TransmitTlsData(s) => {
                tcp.write_all(&outgoing[..out_len]).map_err(|e| format!("send failed ({e})"))?; out_len = 0; s.done();
            }
            ConnectionState::BlockedHandshake => need_read = true,
            ConnectionState::WriteTraffic(mut w) => {
                if !sent {
                    let n = w.encrypt(request.as_bytes(), &mut outgoing[out_len..]).map_err(|e| format!("tls encrypt: {e:?}"))?;
                    tcp.write_all(&outgoing[..out_len + n]).map_err(|e| format!("send failed ({e})"))?; out_len = 0; sent = true;
                } else if peer_closed || eof { break; } else { need_read = true; }
            }
            ConnectionState::ReadTraffic(mut r) => {
                while let Some(rec) = r.next_record() {
                    let rec = rec.map_err(|e| format!("TLS error: {e}"))?;
                    if raw.len() + rec.payload.len() > max_body + 16 * 1024 { return Err(format!("response larger than {max_body} bytes")); }
                    raw.extend_from_slice(rec.payload);
                    if header.is_none() {
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let mut total = None; let mut chunked = false;
                            if let Ok(h) = core::str::from_utf8(&raw[..pos]) {
                                for line in h.lines().skip(1) {
                                    if let Some((key, value)) = line.split_once(':') {
                                        if key.eq_ignore_ascii_case("content-length") { total = value.trim().parse::<usize>().ok(); }
                                        if key.eq_ignore_ascii_case("transfer-encoding") { chunked = true; }
                                    }
                                }
                            }
                            header = Some((pos + 4, if chunked { None } else { total }));
                        }
                    }
                    if let Some((offset, total)) = header { progress(raw.len().saturating_sub(offset), total); }
                }
            }
            ConnectionState::PeerClosed => peer_closed = true,
            ConnectionState::Closed => { peer_closed = true; break; }
            _ => need_read = true,
        }
        if discard > 0 { incoming.copy_within(discard..in_len, 0); in_len -= discard; }
        if need_read {
            if eof { if sent { break; } return Err("server closed the connection during the TLS handshake".into()); }
            if in_len == incoming.len() { return Err("TLS record larger than buffer".into()); }
            match tcp.read(&mut incoming[in_len..], timeout_ms) {
                Ok(0) => eof = true,
                Ok(n) => in_len += n,
                Err(e) => return Err(format!("receive failed or timed out ({e})")),
            }
        }
    }
    let (status, head, body, exact) = http::decode(&raw, max_body).map_err(|e| match e {
        http::BodyError::Truncated => "download incomplete: connection ended before the full body arrived".to_string(),
        http::BodyError::TooLarge => format!("response larger than {max_body} bytes"),
        other => format!("malformed HTTP response ({other:?})"),
    })?;
    let head = String::from_utf8_lossy(head).to_string();
    let tls_version = conn.protocol_version().map(|v| format!("{v:?}")).unwrap_or_default();
    let cipher = conn.negotiated_cipher_suite().map(|c| format!("{:?}", c.suite())).unwrap_or_default();
    Ok(Response { peer, status, head, body, tls_version, cipher, clean_close: peer_closed, exact_length: exact })
}
