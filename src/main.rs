//! `warkdown` CLI: single zero-dependency binary replacing Python + BeautifulSoup +
//! markdownify + readability-cli.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use warkdown::cli::{
    self, normalize_url_input, parse_byte_size, parse_fetch_flag, parse_limit_flag, prog_name,
    report_unknown_opt, split_opt, take_val, warn_limit_hits, write_page_dir,
};
use warkdown::fetch::{self, FetchOptions};
use warkdown::html::ParseLimits;
use warkdown::markdown::DEFAULT_MAX_MD_DEPTH;
use warkdown::page::{self, PageInput, RenderOptions, DEFAULT_MAX_BYTES, HEADROOM};

fn print_usage() {
    eprintln!(
        "\
warkdown — single-binary HTML -> Readability -> Markdown engine (zero dependencies)

USAGE:
  warkdown [md] [OPTIONS] [FILE|URL|-]     Convert HTML file, URL, or stdin to Markdown
  warkdown fetch URL [OPTIONS]             Fetch http(s):// URL -> Markdown on stdout
  warkdown readable [OPTIONS] [FILE|URL|-] Extract readable article (drop-in for readability-cli)
  warkdown page URL OUTDIR [PROXY] [OPTIONS]
                                           Fetch URL and render page.md + page.json + source.*

MD / FETCH OPTIONS:
  --base-url-for-links URL
                          Override base URL for resolving relative links/images on file/stdin
                          inputs (auto-detected from URL, <base>, canonical, or og:url)
  -o, --output PATH       Write output to file instead of stdout
  --no-readability,--full Skip readability extraction; clean DOM directly
  --no-chrome-strip       Keep nav/aside/header/footer chrome
  --title                 Prepend `# <title>` heading when missing
  --front-matter          Emit full page-markdown YAML front matter
  --max-bytes SIZE        Bound output to SIZE bytes (accepts suffixes like 16k, 256KiB, 1M)
  --content-type CT       Content-Type hint for charset/classification
  --json                  Output JSON {{\"markdown\": ..., \"meta\": ...}}
  -q, --quiet             Suppress non-error stderr messages

READABLE OPTIONS (readability-cli compatible):
  --base-url-for-links URL
                          Override base URL for relative links/images (aliases: --base, -b)
  -o, --output PATH       Write output to file instead of stdout
  --json, -j              Output article JSON (title, html-content, text-content, ...)
  --keep-classes          Preserve class attributes in extracted HTML
  --low-confidence MODE   keep | force | exit (default: keep)
  --quiet, -q             Suppress non-error stderr messages
  --properties, -p LIST   Accepted for compatibility

HTTP / PAGE OPTIONS (work on page, fetch, and URL inputs):
  --proxy URL                   Proxy URL (socks5://, socks5h://, http://)
  --archive-url URL             Archive URL recorded in YAML front matter
  --max-bytes SIZE              Bound rendition to SIZE bytes (min 8192, default 2.5MiB)
  --no-browser                  Disable headless Chromium fallback for JS shells
  --no-readability              Disable readability pass
  --browser-profile PROFILE     chrome (default) | firefox | minimal | none
  -H, --header 'Name: Value'    Add/override HTTP header (repeatable; 'Name:' removes default)
  -A, --user-agent UA           Override User-Agent header (also passed to Chromium)
  --accept-language LANG        Override Accept-Language (also passed to Chromium)
  -e, --referer URL             Set Referer header (updates Sec-Fetch-Site to cross-site)
  --cookie DATA_OR_FILE         Pass cookies / cookie jar file to curl (-b in page mode)
  --timeout SECS                Fetch timeout in seconds (default: 60)
  --max-redirs N                Maximum HTTP redirects (default: 5)
  --curl-bin PATH               Curl binary to invoke (e.g. curl_chrome116 / curl-impersonate)
  --curl-arg ARG                Extra raw argument forwarded to curl (repeatable)
  -- [CURL_ARGS...]             Forward remaining arguments to curl (in page mode)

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

fn curl_fetch(url_str: &str, opts: &FetchOptions, _ca: &[PathBuf]) -> Result<PageInput, String> {
    fetch::fetch_mem(url_str, opts)
}

fn run_page(args: &[String]) -> u8 {
    let mut positional: Vec<String> = Vec::new();
    let mut archive_url = String::new();
    let mut max_bytes = DEFAULT_MAX_BYTES;
    let mut parse_limits = ParseLimits::default();
    let mut max_md_depth = DEFAULT_MAX_MD_DEPTH;
    let mut use_browser = true;
    let mut use_readability = true;
    let mut quiet = false;
    let mut fetch_opts = FetchOptions::default();

    let mut i = 0;
    while i < args.len() {
        let raw = args[i].as_str();
        if raw == "--" {
            fetch_opts.curl_args.extend(args[i + 1..].iter().cloned());
            break;
        }
        let (flag, inline) = split_opt(raw);
        if let Some(res) =
            parse_fetch_flag("page-markdown", flag, inline, args, &mut i, &mut fetch_opts, true)
        {
            if let Err(c) = res {
                return c;
            }
            i += 1;
            continue;
        }
        if let Some(res) = parse_limit_flag(
            "page-markdown",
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
            "-q" | "--quiet" => quiet = true,
            "--archive-url" => match take_val(args, &mut i, inline, "page-markdown", "--archive-url") {
                Ok(v) => archive_url = v.to_string(),
                Err(c) => return c,
            },
            "--max-bytes" => {
                let val = match take_val(args, &mut i, inline, "page-markdown", "--max-bytes") {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match parse_byte_size(val) {
                    Some(n) => max_bytes = n,
                    None => {
                        eprintln!(
                            "page-markdown: invalid --max-bytes '{val}' (expected integer bytes or size like 32k, 256KiB, 4M)"
                        );
                        return 2;
                    }
                }
            }
            "--no-browser" => use_browser = false,
            "--no-readability" => use_readability = false,
            "--curl-bin" => match take_val(args, &mut i, inline, "page-markdown", "--curl-bin") {
                Ok(v) => fetch_opts.curl_bin = v.to_string(),
                Err(c) => return c,
            },
            "--curl-arg" => match take_val(args, &mut i, inline, "page-markdown", "--curl-arg") {
                Ok(v) => fetch_opts.curl_args.push(v.to_string()),
                Err(c) => return c,
            },
            a if a.starts_with('-') => {
                report_unknown_opt("page-markdown", raw, true);
                return 2;
            }
            other => positional.push(other.to_string()),
        }
        i += 1;
    }

    if positional.len() < 2 || positional.len() > 3 {
        eprintln!(
            "page-markdown: expected URL and OUTDIR.\n\
             Usage: warkdown page URL OUTDIR [PROXY] [OPTIONS] [-- CURL_ARGS...]\n\
             Tip: to print Markdown directly to stdout, run 'warkdown URL' instead."
        );
        return 2;
    }

    let Some(url_str) = normalize_url_input(&positional[0], false) else {
        eprintln!(
            "page-markdown: '{}' is not an http(s):// URL (to convert a local file, run 'warkdown {}' instead)",
            positional[0], positional[0]
        );
        return 2;
    };
    let outdir = Path::new(&positional[1]);
    if fetch_opts.proxy.is_empty()
        && let Some(p) = positional.get(2)
    {
        fetch_opts.proxy = p.clone();
    }

    if max_bytes < 4 * HEADROOM {
        eprintln!(
            "page-markdown: --max-bytes {max_bytes} is too small (minimum is {} / 8k to leave room for front matter)",
            4 * HEADROOM
        );
        return 2;
    }
    if let Err(e) = fs::create_dir_all(outdir) {
        eprintln!("page-markdown: failed to create output directory '{}': {e}", outdir.display());
        return 1;
    }

    let fetched = match fetch::fetch(&url_str, outdir, &fetch_opts) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("page-markdown: fetch failed: {e}");
            return 1;
        }
    };

    let opts = RenderOptions {
        archive_url,
        fetched_at: fetch::utc_now_rfc3339(),
        max_bytes,
        use_readability,
        parse_limits,
        max_md_depth,
    };

    let fetch_opts_for_browser = fetch_opts.clone();
    let rerender =
        use_browser.then_some(move |u: &str| fetch::render_dom(u, &fetch_opts_for_browser));

    let (markdown_out, meta) = page::render_with_browser(&fetched, &opts, rerender);
    warn_limit_hits("page-markdown", meta.limits_hit, parse_limits, max_md_depth, quiet);

    write_page_dir("page-markdown", outdir, &fetched, &markdown_out, &meta, quiet)
}

fn main() -> ExitCode {
    let raw_args: Vec<String> = env::args().collect();
    let args = &raw_args[1..];
    let code = match prog_name(&raw_args, "warkdown") {
        "page-markdown" => run_page(args),
        "readable" => cli::run_readable("warkdown", args, print_usage, &curl_fetch),
        _ => match args.first().map(|s| s.as_str()) {
            Some("page") => run_page(&args[1..]),
            Some("readable") => cli::run_readable("warkdown", &args[1..], print_usage, &curl_fetch),
            Some("md" | "markdown" | "fetch") => {
                cli::run_md("warkdown", &args[1..], print_usage, &curl_fetch)
            }
            Some("-V" | "-v" | "--version") => {
                println!("warkdown {}", env!("CARGO_PKG_VERSION"));
                0
            }
            _ => cli::run_md("warkdown", args, print_usage, &curl_fetch),
        },
    };
    ExitCode::from(code)
}
