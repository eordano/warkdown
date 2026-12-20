//! `warkdown-standalone`: 100% self-contained single binary with built-in pure-Rust
//! HTTP/1.1 + rustls TLS 1.2/1.3 + SOCKS5h + HTTP CONNECT + gzip/deflate + HTML5 +
//! Readability + standardization + Markdown.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use warkdown::cli::{
    self, normalize_url_input, parse_byte_size, parse_fetch_flag, parse_limit_flag, prog_name,
    report_unknown_opt, split_opt, take_val, warn_limit_hits, write_output, write_page_dir,
};
use warkdown::fetch::{self, FetchOptions};
use warkdown::html::ParseLimits;
use warkdown::http_native::{self, ReadWrite, TlsConnector};
use warkdown::json::JsonValue;
use warkdown::markdown::DEFAULT_MAX_MD_DEPTH;
use warkdown::page::{self, PageInput, RenderOptions, DEFAULT_MAX_BYTES, HEADROOM};

const PROG: &str = "warkdown-standalone";

const DEFAULT_CA_PATHS: &[&str] = &[
    "/etc/ssl/certs/ca-certificates.crt",
    "/etc/ssl/certs/ca-bundle.crt",
    "/etc/pki/tls/certs/ca-bundle.crt",
    "/etc/ssl/cert.pem",
];

struct RustlsConnector {
    config: Arc<ClientConfig>,
}

impl RustlsConnector {
    fn new(extra_ca_files: &[PathBuf]) -> Result<Self, String> {
        let mut roots = RootCertStore::empty();
        let mut loaded_any = false;

        let mut candidates: Vec<PathBuf> = extra_ca_files.to_vec();
        if let Ok(env_ca) = env::var("SSL_CERT_FILE")
            && !env_ca.is_empty()
        {
            candidates.push(PathBuf::from(env_ca));
        }
        candidates.extend(DEFAULT_CA_PATHS.iter().map(PathBuf::from));

        for path in candidates {
            if !path.is_file() {
                continue;
            }
            let iter = CertificateDer::pem_file_iter(&path)
                .map_err(|e| format!("reading CA bundle {}: {e}", path.display()))?;
            let count = iter
                .flatten()
                .filter(|cert| roots.add(cert.clone()).is_ok())
                .count();
            if count > 0 {
                loaded_any = true;
                if !extra_ca_files.contains(&path) {
                    break;
                }
            }
        }

        if !loaded_any {
            return Err(
                "no TLS root CA bundle found (set SSL_CERT_FILE or pass --ca-cert PATH)"
                    .to_string(),
            );
        }

        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("rustls protocol config: {e}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();

        Ok(Self {
            config: Arc::new(config),
        })
    }
}

impl TlsConnector for RustlsConnector {
    fn connect(&self, host: &str, stream: TcpStream) -> Result<Box<dyn ReadWrite>, String> {
        let server_name = ServerName::try_from(host.to_string())
            .map_err(|_| format!("invalid TLS server name '{host}'"))?;
        let conn = ClientConnection::new(Arc::clone(&self.config), server_name)
            .map_err(|e| format!("TLS init for '{host}': {e}"))?;
        Ok(Box::new(StreamOwned::new(conn, stream)))
    }
}

fn native_fetch_with_outdir(
    url_str: &str,
    outdir: Option<&Path>,
    fetch_opts: &FetchOptions,
    ca_files: &[PathBuf],
) -> Result<PageInput, String> {
    // Lazy TLS init allows air-gapped http:// runs while still supporting http:// -> https:// redirects when CA roots exist.
    let needs_tls = url_str.len() >= 8 && url_str[..8].eq_ignore_ascii_case("https://");
    if needs_tls || !ca_files.is_empty() {
        let tls = RustlsConnector::new(ca_files).map_err(|e| format!("TLS setup failed: {e}"))?;
        http_native::fetch_direct(url_str, outdir, fetch_opts, &tls)
    } else {
        match RustlsConnector::new(ca_files) {
            Ok(tls) => http_native::fetch_direct(url_str, outdir, fetch_opts, &tls),
            Err(_) => http_native::fetch_direct(url_str, outdir, fetch_opts, &http_native::NoTls),
        }
    }
}

fn native_fetch_mem(
    url_str: &str,
    fetch_opts: &FetchOptions,
    ca_files: &[PathBuf],
) -> Result<PageInput, String> {
    native_fetch_with_outdir(url_str, None, fetch_opts, ca_files)
}

fn print_usage() {
    eprintln!(
        "\
warkdown-standalone — 100% self-contained single binary (zero external binaries required)

USAGE:
  warkdown-standalone [md] [OPTIONS] [FILE|URL|-]     Convert HTML file, URL, or stdin to Markdown
  warkdown-standalone fetch URL [OPTIONS]             Fetch http(s):// URL in-process -> stdout Markdown
  warkdown-standalone readable [OPTIONS] [FILE|URL|-] Extract readable article (HTML or --json)
  warkdown-standalone page URL OUTDIR [PROXY] [OPTIONS]
                                                      Fetch http(s):// URL in-process -> page.md,
                                                      page.json, source.*, headers.txt

FETCH / PAGE OPTIONS (built-in pure-Rust HTTP/1.1 + rustls TLS + SOCKS5h + gzip):
  --proxy URL                   Proxy URL (socks5://, socks5h://, http://)
  -o, --output PATH             Write output to file instead of stdout (in md/fetch/readable)
  --browser-profile PROFILE     chrome (default) | firefox | minimal | none
  -H, --header 'Name: Value'    Add/override HTTP header (repeatable; 'Name:' removes default)
  -A, --user-agent UA           Override User-Agent header
  --accept-language LANG        Override Accept-Language header
  -e, --referer URL             Set Referer header (updates Sec-Fetch-Site to cross-site)
  --cookie DATA                 Set Cookie header (-b in fetch/page mode)
  --ca-cert PATH                Additional PEM root CA file (repeatable; also reads SSL_CERT_FILE)
  --timeout SECS                Socket timeout in seconds (default: 60)
  --max-redirs N                Maximum HTTP redirects (default: 5)
  --archive-url URL             Archive URL recorded in YAML front matter
  --max-bytes SIZE              Bound rendition to SIZE bytes (accepts 16k, 256KiB, 1M)
  --front-matter                Include YAML front matter (in fetch/md modes)
  --json                        Emit JSON {{\"markdown\": ..., \"meta\": ...}} (in fetch/md modes)
  --no-readability              Disable readability pass
  -q, --quiet                   Suppress non-error stderr messages

SAFETY LIMITS (all runtime-configurable; warnings print to stderr if hit):
  --max-nodes N                 Max HTML DOM nodes (default: 2500000; accepts k/m suffixes)
  --max-depth N                 Max HTML open-element nesting depth (default: 2560)
  --max-attrs N                 Max attributes per HTML element (default: 1280)
  --max-md-depth N              Max Markdown converter recursion depth (default: 384)
  --max-fetch-bytes SIZE        Max raw HTTP response bytes to read (default: 80M)
  --max-header-bytes SIZE       Max HTTP response header bytes (default: 640k)
  --max-decompressed-bytes SIZE Max gunzip/deflate body bytes (default: 160M)"
    );
}

fn run_http_command(args: &[String], stdout_only: bool) -> u8 {
    let mut positional: Vec<String> = Vec::new();
    let mut archive_url = String::new();
    let mut max_bytes = DEFAULT_MAX_BYTES;
    let mut parse_limits = ParseLimits::default();
    let mut max_md_depth = DEFAULT_MAX_MD_DEPTH;
    let mut use_readability = true;
    let mut emit_front_matter = !stdout_only;
    let mut emit_json = false;
    let mut quiet = false;
    let mut output_path: Option<String> = None;
    let mut ca_files: Vec<PathBuf> = Vec::new();
    let mut fetch_opts = FetchOptions::default();

    let mut i = 0;
    while i < args.len() {
        let raw = args[i].as_str();
        let (flag, inline) = split_opt(raw);
        if let Some(res) =
            parse_fetch_flag(PROG, flag, inline, args, &mut i, &mut fetch_opts, true)
        {
            if let Err(c) = res {
                return c;
            }
            i += 1;
            continue;
        }
        if let Some(res) = parse_limit_flag(
            PROG,
            flag,
            inline,
            args,
            &mut i,
            &mut parse_limits,
            &mut max_md_depth,
        ) {
            if let Err(c) = res {
                return c;
            }
            i += 1;
            continue;
        }
        match flag {
            "-h" | "--help" => {
                print_usage();
                return 0;
            }
            "-o" | "--output" => match take_val(args, &mut i, inline, PROG, "--output") {
                Ok(v) => output_path = Some(v.to_string()),
                Err(c) => return c,
            },
            "-q" | "--quiet" => quiet = true,
            "--archive-url" => match take_val(args, &mut i, inline, PROG, "--archive-url") {
                Ok(v) => archive_url = v.to_string(),
                Err(c) => return c,
            },
            "--max-bytes" => {
                let val = match take_val(args, &mut i, inline, PROG, "--max-bytes") {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match parse_byte_size(val) {
                    Some(n) => max_bytes = n,
                    None => {
                        eprintln!(
                            "{PROG}: invalid --max-bytes '{val}' (expected integer bytes or size like 32k, 256KiB, 4M)"
                        );
                        return 2;
                    }
                }
            }
            "--no-readability" | "--full" => use_readability = false,
            "--no-browser" => {}
            "--front-matter" => emit_front_matter = true,
            "--json" => emit_json = true,
            "--ca-cert" => match take_val(args, &mut i, inline, PROG, "--ca-cert") {
                Ok(v) => ca_files.push(PathBuf::from(v)),
                Err(c) => return c,
            },
            a if a.starts_with('-') => {
                report_unknown_opt(PROG, raw, false);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }

    let (raw_url, outdir_opt): (&str, Option<&Path>) = if stdout_only {
        if positional.len() != 1 {
            eprintln!(
                "{PROG}: expected a single URL.\n\
                 Usage: {PROG} fetch URL [OPTIONS] (or '{PROG} URL')"
            );
            return 2;
        }
        (&positional[0], None)
    } else {
        if positional.len() < 2 || positional.len() > 3 {
            eprintln!(
                "{PROG}: expected URL and OUTDIR.\n\
                 Usage: {PROG} page URL OUTDIR [PROXY] [OPTIONS]\n\
                 Tip: to print Markdown directly to stdout, run '{PROG} URL' instead."
            );
            return 2;
        }
        if fetch_opts.proxy.is_empty()
            && let Some(p) = positional.get(2)
        {
            fetch_opts.proxy = p.clone();
        }
        (&positional[0], Some(Path::new(&positional[1])))
    };

    let Some(url_str) = normalize_url_input(raw_url, false) else {
        eprintln!(
            "{PROG}: '{raw_url}' is not an http(s):// URL (to convert a local file, run '{PROG} {raw_url}' instead)"
        );
        return 2;
    };
    if max_bytes < 4 * HEADROOM {
        eprintln!(
            "{PROG}: --max-bytes {max_bytes} is too small (minimum is {} / 8k to leave room for front matter)",
            4 * HEADROOM
        );
        return 2;
    }
    if let Some(dir) = outdir_opt
        && let Err(e) = fs::create_dir_all(dir)
    {
        eprintln!("{PROG}: failed to create output directory '{}': {e}", dir.display());
        return 1;
    }

    let fetched = match native_fetch_with_outdir(&url_str, outdir_opt, &fetch_opts, &ca_files) {
        Ok(p) => p,
        Err(e) => {
            if !quiet {
                eprintln!("{PROG}: fetch failed: {e}");
            }
            return 1;
        }
    };

    let render_opts = RenderOptions {
        archive_url,
        fetched_at: fetch::utc_now_rfc3339(),
        max_bytes,
        use_readability,
        parse_limits,
        max_md_depth,
    };
    let (markdown_out, meta) = page::render(&fetched, &render_opts);
    warn_limit_hits(PROG, meta.limits_hit, parse_limits, max_md_depth, quiet);

    if let Some(outdir) = outdir_opt {
        return write_page_dir(PROG, outdir, &fetched, &markdown_out, &meta, quiet);
    }

    let stdout_payload = if emit_json {
        let obj = JsonValue::Object(vec![
            ("markdown".to_string(), JsonValue::String(markdown_out)),
            ("meta".to_string(), meta.to_json_value()),
        ]);
        format!("{}\n", obj.to_compact_string())
    } else if emit_front_matter {
        markdown_out
    } else if let Some((_, body)) = markdown_out
        .strip_prefix("---\n")
        .and_then(|r| r.split_once("\n---\n\n"))
    {
        body.to_string()
    } else {
        markdown_out
    };

    write_output(PROG, output_path.as_deref(), stdout_payload.as_bytes(), quiet)
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = env::args().collect();
    let args = &raw_args[1..];
    let code = match prog_name(&raw_args, PROG) {
        "page-markdown" => run_http_command(args, false),
        "readable" => cli::run_readable(PROG, args, print_usage, &native_fetch_mem),
        _ => match args.first().map(|s| s.as_str()) {
            Some("page") => run_http_command(&args[1..], false),
            Some("fetch") => run_http_command(&args[1..], true),
            Some("readable") => cli::run_readable(PROG, &args[1..], print_usage, &native_fetch_mem),
            Some("md" | "markdown") => cli::run_md(PROG, &args[1..], print_usage, &native_fetch_mem),
            Some("-V" | "-v" | "--version") => {
                println!("{PROG} {}", env!("CARGO_PKG_VERSION"));
                0
            }
            _ => cli::run_md(PROG, args, print_usage, &native_fetch_mem),
        },
    };
    ExitCode::from(code)
}
