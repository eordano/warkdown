//! Pure-`std` HTTP/1.1 client with SOCKS5/SOCKS5h proxy, HTTP CONNECT proxy,
//! chunked transfer encoding, gzip/deflate decoding, redirect tracking, and a
//! pluggable `TlsConnector` trait (zero external binaries, zero crates in core).

#![cfg(not(target_arch = "wasm32"))]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use crate::fetch::{
    effective_headers, FetchOptions, DEFAULT_MAX_DECOMPRESSED_BYTES, DEFAULT_MAX_HEADER_BYTES,
};
use crate::inflate;
use crate::page::PageInput;
use crate::url;

pub trait ReadWrite: Read + Write {}
impl<T: Read + Write> ReadWrite for T {}

/// Pluggable TLS connector (implemented by `warkdown-standalone` using `rustls`).
pub trait TlsConnector {
    fn connect(&self, host: &str, stream: TcpStream) -> Result<Box<dyn ReadWrite>, String>;
}

/// Default connector when no TLS backend is linked.
pub struct NoTls;

impl TlsConnector for NoTls {
    fn connect(&self, _host: &str, _stream: TcpStream) -> Result<Box<dyn ReadWrite>, String> {
        Err("https:// requires TLS (use warkdown-standalone or --curl-bin curl)".to_string())
    }
}

#[derive(Debug, Clone)]
struct Endpoint {
    scheme: String,
    host: String,
    port: u16,
    path_and_query: String,
    userinfo: Option<(String, String)>,
}

fn parse_endpoint(raw: &str) -> Result<Endpoint, String> {
    let parts = url::parse(raw);
    let scheme = parts
        .scheme
        .ok_or_else(|| format!("missing URL scheme in '{raw}'"))?
        .to_ascii_lowercase();
    let authority = parts
        .authority
        .ok_or_else(|| format!("missing host in '{raw}'"))?;

    let (userinfo, hostport) = match authority.rsplit_once('@') {
        Some((ui, hp)) => {
            let (u, p) = ui.split_once(':').unwrap_or((ui, ""));
            (Some((u.to_string(), p.to_string())), hp)
        }
        None => (None, authority),
    };

    let default_port: u16 = match scheme.as_str() {
        "https" => 443,
        "http" => 80,
        "socks5" | "socks5h" => 1080,
        other => return Err(format!("unsupported scheme '{other}'")),
    };

    let (host, port) = if let Some(rest) = hostport.strip_prefix('[') {
        let (ip, after) = rest
            .split_once(']')
            .ok_or_else(|| format!("malformed IPv6 host in '{raw}'"))?;
        let p = if let Some(ps) = after.strip_prefix(':') {
            ps.parse::<u16>()
                .map_err(|_| format!("invalid port '{ps}'"))?
        } else {
            default_port
        };
        (ip.to_string(), p)
    } else if let Some((h, ps)) = hostport.rsplit_once(':') {
        let p = ps
            .parse::<u16>()
            .map_err(|_| format!("invalid port '{ps}'"))?;
        (h.to_string(), p)
    } else {
        (hostport.to_string(), default_port)
    };

    if host.is_empty() {
        return Err(format!("empty host in '{raw}'"));
    }

    let mut path_and_query = if parts.path.is_empty() {
        "/".to_string()
    } else {
        parts.path.to_string()
    };
    if let Some(q) = parts.query {
        path_and_query.push('?');
        path_and_query.push_str(q);
    }

    Ok(Endpoint {
        scheme,
        host,
        port,
        path_and_query,
        userinfo,
    })
}

fn connect_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addrs: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution failed for {host}:{port}: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("no addresses resolved for {host}:{port}"));
    }
    let mut last_err = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => {
                let _ = stream.set_read_timeout(Some(timeout));
                let _ = stream.set_write_timeout(Some(timeout));
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Err(e) => last_err = Some(e),
        }
    }
    Err(format!(
        "TCP connect failed for {host}:{port}: {}",
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown".to_string())
    ))
}

/// RFC 1928 SOCKS5 / SOCKS5h handshake (always sends ATYP=DOMAIN for hostnames so DNS
/// resolves at the exit proxy, preventing DNS leaks).
fn connect_via_socks5(
    proxy: &Endpoint,
    target_host: &str,
    target_port: u16,
    timeout: Duration,
) -> Result<TcpStream, String> {
    let mut stream = connect_tcp(&proxy.host, proxy.port, timeout)?;

    if proxy.userinfo.is_some() {
        stream
            .write_all(&[0x05, 0x02, 0x00, 0x02])
            .map_err(|e| format!("socks5 greeting write: {e}"))?;
    } else {
        stream
            .write_all(&[0x05, 0x01, 0x00])
            .map_err(|e| format!("socks5 greeting write: {e}"))?;
    }
    let mut method_resp = [0u8; 2];
    stream
        .read_exact(&mut method_resp)
        .map_err(|e| format!("socks5 greeting read: {e}"))?;
    if method_resp[0] != 0x05 {
        return Err(format!("unexpected SOCKS version {}", method_resp[0]));
    }
    match method_resp[1] {
        0x00 => {}
        0x02 => {
            let (u, p) = proxy
                .userinfo
                .as_ref()
                .ok_or_else(|| "socks5 proxy requested auth".to_string())?;
            let ub = u.as_bytes();
            let pb = p.as_bytes();
            if ub.len() > 255 || pb.len() > 255 {
                return Err("socks5 credentials exceed 255 bytes".to_string());
            }
            let mut auth = Vec::with_capacity(3 + ub.len() + pb.len());
            auth.push(0x01);
            auth.push(ub.len() as u8);
            auth.extend_from_slice(ub);
            auth.push(pb.len() as u8);
            auth.extend_from_slice(pb);
            stream
                .write_all(&auth)
                .map_err(|e| format!("socks5 auth write: {e}"))?;
            let mut auth_resp = [0u8; 2];
            stream
                .read_exact(&mut auth_resp)
                .map_err(|e| format!("socks5 auth read: {e}"))?;
            if auth_resp[1] != 0x00 {
                return Err("socks5 authentication failed".to_string());
            }
        }
        other => return Err(format!("socks5 rejected auth methods (0x{other:02x})")),
    }

    let mut req = Vec::with_capacity(7 + target_host.len());
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(ip) = target_host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                req.push(0x01);
                req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                req.push(0x04);
                req.extend_from_slice(&v6.octets());
            }
        }
    } else {
        let hb = target_host.as_bytes();
        if hb.len() > 255 {
            return Err("hostname exceeds SOCKS5 255-byte limit".to_string());
        }
        req.push(0x03);
        req.push(hb.len() as u8);
        req.extend_from_slice(hb);
    }
    req.extend_from_slice(&target_port.to_be_bytes());
    stream
        .write_all(&req)
        .map_err(|e| format!("socks5 connect write: {e}"))?;

    let mut head = [0u8; 4];
    stream
        .read_exact(&mut head)
        .map_err(|e| format!("socks5 connect read: {e}"))?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(format!("socks5 connect failed (REP=0x{:02x})", head[1]));
    }
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream
                .read_exact(&mut skip)
                .map_err(|e| format!("socks5 v4 addr read: {e}"))?;
        }
        0x03 => {
            let mut l = [0u8; 1];
            stream
                .read_exact(&mut l)
                .map_err(|e| format!("socks5 domain len read: {e}"))?;
            let mut skip = vec![0u8; l[0] as usize + 2];
            stream
                .read_exact(&mut skip)
                .map_err(|e| format!("socks5 domain read: {e}"))?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream
                .read_exact(&mut skip)
                .map_err(|e| format!("socks5 v6 addr read: {e}"))?;
        }
        atyp => return Err(format!("socks5 unknown ATYP 0x{atyp:02x}")),
    }

    Ok(stream)
}

fn connect_via_http_tunnel(
    proxy: &Endpoint,
    target_host: &str,
    target_port: u16,
    timeout: Duration,
) -> Result<TcpStream, String> {
    let mut stream = connect_tcp(&proxy.host, proxy.port, timeout)?;
    let authority = format_host_port(target_host, target_port, false);
    let req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("http proxy CONNECT write: {e}"))?;

    let mut resp_bytes = Vec::new();
    let mut buf = [0u8; 1];
    while resp_bytes.len() < 8192 {
        let n = stream
            .read(&mut buf)
            .map_err(|e| format!("http proxy CONNECT read: {e}"))?;
        if n == 0 {
            break;
        }
        resp_bytes.push(buf[0]);
        if resp_bytes.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&resp_bytes);
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    if status != 200 {
        return Err(format!("http proxy CONNECT failed with status {status}"));
    }
    Ok(stream)
}

fn format_host_port(host: &str, port: u16, omit_default: bool) -> String {
    let bracketed = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if omit_default && (port == 80 || port == 443) {
        bracketed
    } else {
        format!("{bracketed}:{port}")
    }
}

type HeaderBlock = (u16, Vec<(String, String)>, String);

fn read_header_block<R: BufRead>(
    reader: &mut R,
    max_header_bytes: usize,
) -> Result<HeaderBlock, String> {
    let mut raw = String::new();
    let mut status_line = String::new();
    let n = reader
        .read_line(&mut status_line)
        .map_err(|e| format!("reading HTTP status line: {e}"))?;
    if n == 0 {
        return Err("empty HTTP response".to_string());
    }
    raw.push_str(&status_line);
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("malformed HTTP status line: {}", status_line.trim()))?;

    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        let bytes = reader
            .read_line(&mut line)
            .map_err(|e| format!("reading HTTP header: {e}"))?;
        if bytes == 0 {
            break;
        }
        raw.push_str(&line);
        if raw.len() > max_header_bytes {
            return Err(format!(
                "HTTP response headers exceeded --max-header-bytes limit ({max_header_bytes} bytes); raise it with --max-header-bytes <SIZE>"
            ));
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    Ok((status, headers, raw))
}

fn read_chunked_body<R: BufRead>(reader: &mut R, limit: usize) -> Result<(Vec<u8>, bool), String> {
    let mut out = Vec::with_capacity(64 * 1024);
    let mut size_line = String::with_capacity(32);
    let mut clipped = false;
    loop {
        size_line.clear();
        let n = reader
            .read_line(&mut size_line)
            .map_err(|e| format!("reading chunk size: {e}"))?;
        if n == 0 {
            break;
        }
        let hex_part = size_line.split(';').next().unwrap_or("").trim();
        if hex_part.is_empty() {
            continue;
        }
        let chunk_len = usize::from_str_radix(hex_part, 16)
            .map_err(|_| format!("invalid chunk size '{hex_part}'"))?;
        if chunk_len == 0 {
            size_line.clear();
            let _ = reader.read_line(&mut size_line);
            break;
        }

        let remaining_budget = limit.saturating_sub(out.len());
        let to_read = chunk_len.min(remaining_budget);
        if to_read > 0 {
            let start = out.len();
            out.resize(start + to_read, 0);
            reader
                .read_exact(&mut out[start..start + to_read])
                .map_err(|e| format!("reading chunk body: {e}"))?;
        }
        if chunk_len > remaining_budget {
            clipped = true;
            break;
        }

        let mut crlf = [0u8; 2];
        let _ = reader.read_exact(&mut crlf);
    }
    Ok((out, clipped))
}

fn read_fixed_body<R: Read>(reader: &mut R, content_len: usize, limit: usize) -> Result<(Vec<u8>, bool), String> {
    let clipped = content_len > limit;
    let to_read = content_len.min(limit);
    let mut out = Vec::with_capacity(to_read.min(2 * 1024 * 1024));
    reader
        .take(to_read as u64)
        .read_to_end(&mut out)
        .map_err(|e| format!("reading HTTP body: {e}"))?;
    Ok((out, clipped))
}

fn read_eof_body<R: Read>(reader: &mut R, limit: usize) -> Result<(Vec<u8>, bool), String> {
    let mut out = Vec::with_capacity(64 * 1024);
    reader
        .take((limit + 1) as u64)
        .read_to_end(&mut out)
        .map_err(|e| format!("reading HTTP EOF body: {e}"))?;
    let clipped = out.len() > limit;
    if clipped {
        out.truncate(limit);
    }
    Ok((out, clipped))
}

fn header_val<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .rev()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

/// Fetch `initial_url` directly in-process using pure Rust sockets (+ optional `TlsConnector`),
/// zero external binaries, recording redirects into `outdir/headers.txt` when `outdir` is given.
pub fn fetch_direct(
    initial_url: &str,
    outdir: Option<&Path>,
    opts: &FetchOptions,
    tls: &dyn TlsConnector,
) -> Result<PageInput, String> {
    let timeout = Duration::from_secs(opts.timeout_secs.max(1));
    let proxy_ep = if opts.proxy.is_empty() {
        None
    } else {
        Some(parse_endpoint(&opts.proxy)?)
    };

    let initial_ep = parse_endpoint(initial_url)?;
    let mut cur_url = initial_url.to_string();
    let mut all_raw_headers = String::new();

    for redir in 0..=opts.max_redirs {
        let ep = parse_endpoint(&cur_url)?;
        let is_https = match ep.scheme.as_str() {
            "https" => true,
            "http" => false,
            other => return Err(format!("unsupported URL scheme '{other}'")),
        };

        let (mut stream, use_absolute_uri): (Box<dyn ReadWrite>, bool) = match &proxy_ep {
            None => {
                let tcp = connect_tcp(&ep.host, ep.port, timeout)?;
                if is_https {
                    (tls.connect(&ep.host, tcp)?, false)
                } else {
                    (Box::new(tcp), false)
                }
            }
            Some(p) if p.scheme == "socks5" || p.scheme == "socks5h" => {
                let tcp = connect_via_socks5(p, &ep.host, ep.port, timeout)?;
                if is_https {
                    (tls.connect(&ep.host, tcp)?, false)
                } else {
                    (Box::new(tcp), false)
                }
            }
            Some(p) if p.scheme == "http" => {
                if is_https {
                    let tcp = connect_via_http_tunnel(p, &ep.host, ep.port, timeout)?;
                    (tls.connect(&ep.host, tcp)?, false)
                } else {
                    let tcp = connect_tcp(&p.host, p.port, timeout)?;
                    (Box::new(tcp), true)
                }
            }
            Some(p) => return Err(format!("unsupported proxy scheme '{}'", p.scheme)),
        };

        let target_uri = if use_absolute_uri {
            cur_url.clone()
        } else {
            ep.path_and_query.clone()
        };
        let host_header = format_host_port(&ep.host, ep.port, true);
        let mut req = format!("GET {target_uri} HTTP/1.1\r\nHost: {host_header}\r\n");

        let headers = effective_headers(opts);
        let mut has_accept_encoding = false;
        let mut has_connection = false;
        let same_host = ep.host.eq_ignore_ascii_case(&initial_ep.host);

        for (k, v) in &headers {
            if k.eq_ignore_ascii_case("host") {
                continue;
            }
            if k.eq_ignore_ascii_case("accept-encoding") {
                has_accept_encoding = true;
            }
            if k.eq_ignore_ascii_case("connection") {
                has_connection = true;
            }
            if !same_host && (k.eq_ignore_ascii_case("authorization") || k.eq_ignore_ascii_case("cookie")) {
                continue;
            }
            req.push_str(k);
            req.push_str(": ");
            req.push_str(v);
            req.push_str("\r\n");
        }
        if same_host
            && let Some(ref cookie) = opts.cookie
                && !cookie.is_empty() && !Path::new(cookie).is_file() {
                    req.push_str("Cookie: ");
                    req.push_str(cookie);
                    req.push_str("\r\n");
                }
        if !has_accept_encoding {
            req.push_str("Accept-Encoding: gzip, deflate\r\n");
        }
        if !has_connection {
            req.push_str("Connection: close\r\n");
        }
        req.push_str("\r\n");

        stream
            .write_all(req.as_bytes())
            .map_err(|e| format!("writing HTTP request: {e}"))?;
        let _ = stream.flush();

        let mut reader = BufReader::with_capacity(64 * 1024, stream);
        let max_hdr = if opts.max_header_bytes == 0 {
            DEFAULT_MAX_HEADER_BYTES
        } else {
            opts.max_header_bytes
        };
        let (status, resp_headers, raw_block) = loop {
            let (st, hdrs, raw) = read_header_block(&mut reader, max_hdr)?;
            all_raw_headers.push_str(&raw);
            if (100..200).contains(&st) {
                continue;
            }
            break (st, hdrs, raw);
        };
        let _ = raw_block;

        if (300..400).contains(&status) && redir < opts.max_redirs
            && let Some(loc) = header_val(&resp_headers, "location") {
                let next = url::resolve(&cur_url, loc);
                if url::is_http_url(&next) {
                    cur_url = next;
                    continue;
                }
            }

        let is_chunked = header_val(&resp_headers, "transfer-encoding")
            .map(|te| te.to_ascii_lowercase().contains("chunked"))
            .unwrap_or(false);
        let (mut body, clipped) = if status == 204 || status == 304 {
            (Vec::new(), false)
        } else if is_chunked {
            read_chunked_body(&mut reader, opts.limit)?
        } else if let Some(cl_str) = header_val(&resp_headers, "content-length") {
            let cl = cl_str
                .trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid Content-Length '{cl_str}'"))?;
            read_fixed_body(&mut reader, cl, opts.limit)?
        } else {
            read_eof_body(&mut reader, opts.limit)?
        };

        if !clipped && !body.is_empty()
            && let Some(ce) = header_val(&resp_headers, "content-encoding") {
                let max_decomp = if opts.max_decompressed_bytes == 0 {
                    DEFAULT_MAX_DECOMPRESSED_BYTES
                } else {
                    opts.max_decompressed_bytes
                };
                let ce_l = ce.trim().to_ascii_lowercase();
                if ce_l == "gzip" || ce_l == "x-gzip" {
                    body = inflate::gunzip(&body, max_decomp).map_err(|e| {
                        format!(
                            "{e} (active --max-decompressed-bytes={max_decomp}; raise with --max-decompressed-bytes <SIZE>)"
                        )
                    })?;
                } else if ce_l == "deflate" {
                    body = inflate::inflate_http_deflate(&body, max_decomp).map_err(|e| {
                        format!(
                            "{e} (active --max-decompressed-bytes={max_decomp}; raise with --max-decompressed-bytes <SIZE>)"
                        )
                    })?;
                }
            }

        if let Some(dir) = outdir {
            let _ = fs::write(dir.join("headers.txt"), &all_raw_headers);
        }

        let content_type = header_val(&resp_headers, "content-type")
            .unwrap_or("")
            .to_string();

        return Ok(PageInput {
            url: initial_url.to_string(),
            final_url: cur_url,
            status,
            content_type,
            body,
            clipped,
        });
    }

    Err(format!("exceeded maximum redirects ({})", opts.max_redirs))
}
