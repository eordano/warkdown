//! Native-only HTTP fetching (via `curl` or `curl-impersonate`), headless DOM rendering
//! (via `chromium`), HTTP redirect header parsing, and UTC RFC 3339 timestamps.

#![cfg(not(target_arch = "wasm32"))]

use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::page::PageInput;
use crate::url;

pub const FETCH_LIMIT: usize = 80 * 1024 * 1024;
pub const FETCH_TIMEOUT_SECS: u64 = 60;
pub const DEFAULT_MAX_REDIRS: u32 = 5;
pub const DEFAULT_MAX_HEADER_BYTES: usize = 640 * 1024;
pub const DEFAULT_MAX_DECOMPRESSED_BYTES: usize = 160 * 1024 * 1024;

const CHROME_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36";
const FIREFOX_UA: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:155.0) Gecko/20100101 Firefox/155.0";
const MINIMAL_ACCEPT: &str = "text/html,application/xhtml+xml,text/markdown;q=0.9,text/plain;q=0.8,application/json;q=0.8,*/*;q=0.5";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserProfile {
    /// Full modern Chrome navigation header set & wire order (Sec-CH-UA, Sec-Fetch-*, Accept-Language).
    Chrome,
    /// Full modern Firefox navigation header set & wire order.
    Firefox,
    /// Legacy minimal header set (User-Agent + Accept only).
    Minimal,
    /// Emit no default headers (ideal when delegating to `curl-impersonate` or fully custom headers).
    None,
}

impl BrowserProfile {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "chrome" | "chromium" => Some(Self::Chrome),
            "firefox" => Some(Self::Firefox),
            "minimal" => Some(Self::Minimal),
            "none" | "raw" => Some(Self::None),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FetchOptions {
    pub proxy: String,
    pub limit: usize,
    pub timeout_secs: u64,
    pub max_redirs: u32,
    pub max_header_bytes: usize,
    pub max_decompressed_bytes: usize,
    pub browser_profile: BrowserProfile,
    pub user_agent: Option<String>,
    pub accept_language: Option<String>,
    pub referer: Option<String>,
    pub cookie: Option<String>,
    pub headers: Vec<String>,
    pub curl_bin: String,
    pub curl_args: Vec<String>,
}

impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            proxy: String::new(),
            limit: FETCH_LIMIT,
            timeout_secs: FETCH_TIMEOUT_SECS,
            max_redirs: DEFAULT_MAX_REDIRS,
            max_header_bytes: DEFAULT_MAX_HEADER_BYTES,
            max_decompressed_bytes: DEFAULT_MAX_DECOMPRESSED_BYTES,
            browser_profile: BrowserProfile::Chrome,
            user_agent: None,
            accept_language: None,
            referer: None,
            cookie: None,
            headers: Vec::new(),
            curl_bin: "curl".to_string(),
            curl_args: Vec::new(),
        }
    }
}

/// Rewrite `socks5://` to `socks5h://` so DNS resolves through the proxy.
pub fn socks_h(proxy: &str) -> String {
    if let Some(rest) = proxy.strip_prefix("socks5://") {
        format!("socks5h://{rest}")
    } else {
        proxy.to_string()
    }
}

fn upsert_header(headers: &mut Vec<(String, String)>, name: &str, value: String) {
    if let Some(entry) = headers
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
    {
        entry.1 = value;
    } else {
        headers.push((name.to_string(), value));
    }
}

fn remove_header(headers: &mut Vec<(String, String)>, name: &str) {
    headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
}

/// Compute the final ordered list of HTTP headers for a `FetchOptions` configuration.
pub fn effective_headers(opts: &FetchOptions) -> Vec<(String, String)> {
    let sec_fetch_site = if opts.referer.is_some() {
        "cross-site"
    } else {
        "none"
    };

    let mut headers: Vec<(String, String)> = match opts.browser_profile {
        BrowserProfile::Chrome => vec![
            (
                "sec-ch-ua".to_string(),
                "\"Chromium\";v=\"159\", \"Not=A?Brand\";v=\"24\", \"Google Chrome\";v=\"159\""
                    .to_string(),
            ),
            ("sec-ch-ua-mobile".to_string(), "?0".to_string()),
            ("sec-ch-ua-platform".to_string(), "\"Linux\"".to_string()),
            ("Upgrade-Insecure-Requests".to_string(), "1".to_string()),
            ("User-Agent".to_string(), CHROME_UA.to_string()),
            (
                "Accept".to_string(),
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8"
                    .to_string(),
            ),
            ("Sec-Fetch-Site".to_string(), sec_fetch_site.to_string()),
            ("Sec-Fetch-Mode".to_string(), "navigate".to_string()),
            ("Sec-Fetch-User".to_string(), "?1".to_string()),
            ("Sec-Fetch-Dest".to_string(), "document".to_string()),
            ("Accept-Language".to_string(), "en-US,en;q=0.9".to_string()),
        ],
        BrowserProfile::Firefox => vec![
            ("User-Agent".to_string(), FIREFOX_UA.to_string()),
            (
                "Accept".to_string(),
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8".to_string(),
            ),
            ("Accept-Language".to_string(), "en-US,en;q=0.5".to_string()),
            ("Upgrade-Insecure-Requests".to_string(), "1".to_string()),
            ("Sec-Fetch-Dest".to_string(), "document".to_string()),
            ("Sec-Fetch-Mode".to_string(), "navigate".to_string()),
            ("Sec-Fetch-Site".to_string(), sec_fetch_site.to_string()),
            ("Sec-Fetch-User".to_string(), "?1".to_string()),
        ],
        BrowserProfile::Minimal => vec![
            ("User-Agent".to_string(), CHROME_UA.to_string()),
            ("Accept".to_string(), MINIMAL_ACCEPT.to_string()),
        ],
        BrowserProfile::None => Vec::new(),
    };

    if let Some(ref ua) = opts.user_agent {
        upsert_header(&mut headers, "User-Agent", ua.clone());
    }
    if let Some(ref al) = opts.accept_language {
        upsert_header(&mut headers, "Accept-Language", al.clone());
    }
    if let Some(ref referer) = opts.referer {
        upsert_header(&mut headers, "Referer", referer.clone());
    }

    for raw in &opts.headers {
        if let Some((name, val)) = raw.split_once(':') {
            let name = name.trim();
            let val = val.trim();
            if name.is_empty() {
                continue;
            }
            if val.is_empty() {
                remove_header(&mut headers, name);
            } else {
                upsert_header(&mut headers, name, val.to_string());
            }
        } else if let Some(name) = raw.strip_suffix(';') {
            let name = name.trim();
            if !name.is_empty() {
                remove_header(&mut headers, name);
            }
        }
    }

    headers
}

/// Build the full `curl` argument vector (pure function for easy inspection and unit testing).
pub fn build_curl_args(url_str: &str, headers_path: &Path, opts: &FetchOptions) -> Vec<String> {
    let mut args = vec![
        "-sS".to_string(),
        "-L".to_string(),
        "--max-redirs".to_string(),
        opts.max_redirs.to_string(),
        "--proto".to_string(),
        "=http,https".to_string(),
        "--proto-redir".to_string(),
        "=http,https".to_string(),
        "--compressed".to_string(),
        "--max-time".to_string(),
        opts.timeout_secs.to_string(),
    ];

    for (name, val) in effective_headers(opts) {
        args.push("-H".to_string());
        args.push(format!("{name}: {val}"));
    }

    if let Some(ref cookie) = opts.cookie {
        args.push("-b".to_string());
        args.push(cookie.clone());
    }

    if !opts.proxy.is_empty() {
        args.push("-x".to_string());
        args.push(socks_h(&opts.proxy));
    }

    for extra in &opts.curl_args {
        args.push(extra.clone());
    }

    args.push("-D".to_string());
    args.push(headers_path.to_str().unwrap_or("headers.txt").to_string());
    args.push("-o".to_string());
    args.push("-".to_string());
    args.push(url_str.to_string());
    args
}

/// Parse status code, content-type, and final URL from `curl -D` header dump across redirects.
pub fn parse_headers(text: &str, initial_url: &str) -> (Option<u16>, String, String) {
    let normalized = text.replace("\r\n", "\n");
    let blocks: Vec<&str> = normalized
        .split("\n\n")
        .filter(|b| b.trim_start().starts_with("HTTP/"))
        .collect();

    let mut status: Option<u16> = None;
    let mut content_type = String::new();
    let mut final_url = initial_url.to_string();

    for (i, block) in blocks.iter().enumerate() {
        let mut lines = block.trim().lines();
        let Some(first) = lines.next() else {
            continue;
        };
        let code = first
            .split_whitespace()
            .nth(1)
            .and_then(|tok| tok.parse::<u16>().ok());

        let mut location: Option<String> = None;
        let mut ct = String::new();
        for line in lines {
            if let Some((name, val)) = line.split_once(':') {
                let k = name.trim().to_ascii_lowercase();
                let v = val.trim();
                if k == "location" {
                    location = Some(v.to_string());
                } else if k == "content-type" {
                    ct = v.to_string();
                }
            }
        }

        if let Some(c) = code {
            if (300..400).contains(&c) && location.is_some() && i + 1 < blocks.len() {
                final_url = url::resolve(&final_url, location.as_deref().unwrap_or(""));
                continue;
            }
            if c == 100 {
                continue;
            }
            status = Some(c);
            content_type = ct;
        }
    }

    (status, content_type, final_url)
}

/// Fetch `url_str` using `curl` (or custom `--curl-bin`), writing raw headers to `outdir/headers.txt`.
pub fn fetch(url_str: &str, outdir: &Path, opts: &FetchOptions) -> Result<PageInput, String> {
    fetch_with_headers(url_str, &outdir.join("headers.txt"), opts)
}

/// Fetch `url_str` into memory using `curl`, cleaning up the temporary header dump file.
pub fn fetch_mem(url_str: &str, opts: &FetchOptions) -> Result<PageInput, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let headers_path =
        std::env::temp_dir().join(format!("warkdown-hdr-{}-{nanos}.txt", std::process::id()));
    let res = fetch_with_headers(url_str, &headers_path, opts);
    let _ = fs::remove_file(&headers_path);
    res
}

fn fetch_with_headers(
    url_str: &str,
    headers_path: &Path,
    opts: &FetchOptions,
) -> Result<PageInput, String> {
    let args = build_curl_args(url_str, headers_path, opts);

    let mut cmd = Command::new(&opts.curl_bin);
    cmd.args(&args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        format!(
            "failed to spawn {}: {e} (install curl, pass --curl-bin PATH, or use warkdown-standalone)",
            opts.curl_bin
        )
    })?;

    let mut body = Vec::new();
    let mut clipped = false;
    if let Some(mut stdout) = child.stdout.take() {
        let mut limited = stdout.by_ref().take((opts.limit + 1) as u64);
        limited
            .read_to_end(&mut body)
            .map_err(|e| format!("reading {} stdout: {e}", opts.curl_bin))?;
        if body.len() > opts.limit {
            clipped = true;
            body.truncate(opts.limit);
            let _ = child.kill();
        }
    }

    let mut stderr_buf = Vec::new();
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_end(&mut stderr_buf);
    }
    let exit_status = child
        .wait()
        .map_err(|e| format!("waiting on {}: {e}", opts.curl_bin))?;

    let head = fs::read(headers_path)
        .map(|b| b.into_iter().map(|c| c as char).collect::<String>())
        .unwrap_or_default();

    let (status_opt, content_type, final_url) = parse_headers(&head, url_str);
    if !clipped && !exit_status.success() {
        let err_text = String::from_utf8_lossy(&stderr_buf);
        let snippet: String = err_text.trim().chars().take(300).collect();
        return Err(format!(
            "{} exit {}: {snippet}",
            opts.curl_bin,
            exit_status.code().unwrap_or(-1)
        ));
    }
    let status = status_opt.ok_or_else(|| "no HTTP response".to_string())?;

    Ok(PageInput {
        url: url_str.to_string(),
        final_url,
        status,
        content_type,
        body,
        clipped,
    })
}

/// Render a JS-heavy shell page via headless Chromium `--dump-dom`.
pub fn render_dom(url_str: &str, opts: &FetchOptions) -> Option<String> {
    let mut cmd = Command::new("chromium");
    cmd.args([
        "--headless=new",
        "--no-sandbox",
        "--disable-gpu",
        "--disable-dev-shm-usage",
        "--hide-scrollbars",
        "--user-data-dir=/tmp/chrome-markdown",
        "--virtual-time-budget=15000",
    ]);
    if !opts.proxy.is_empty() {
        cmd.arg(format!("--proxy-server={}", opts.proxy));
    }
    if let Some(ref ua) = opts.user_agent {
        cmd.arg(format!("--user-agent={ua}"));
    }
    if let Some(ref lang) = opts.accept_language
        && let Some(primary) = lang.split(',').next() {
            let primary = primary.split(';').next().unwrap_or("").trim();
            if !primary.is_empty() {
                cmd.arg(format!("--lang={primary}"));
            }
        }
    cmd.args(["--dump-dom", url_str]);
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());

    let output = cmd.output().ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        None
    }
}

/// Current UTC time as `YYYY-MM-DDTHH:MM:SSZ` using Howard Hinnant's civil-from-days algorithm.
pub fn utc_now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format_unix_utc(secs)
}

pub fn format_unix_utc(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{minute:02}:{second:02}Z")
}
