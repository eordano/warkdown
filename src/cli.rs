use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

use crate::dom::LimitHits;
use crate::encoding;
use crate::fetch::{self, BrowserProfile, FetchOptions};
use crate::html::ParseLimits;
use crate::json::JsonValue;
use crate::markdown::DEFAULT_MAX_MD_DEPTH;
use crate::page::{self, PageInput, PageMeta, RenderOptions, DEFAULT_MAX_BYTES};
use crate::readability::{self, ReadabilityOptions};
use crate::url;

pub type UrlFetcher<'a> = &'a dyn Fn(&str, &FetchOptions, &[PathBuf]) -> Result<PageInput, String>;

pub fn split_opt(arg: &str) -> (&str, Option<&str>) {
    if arg.starts_with("--")
        && let Some((k, v)) = arg.split_once('=')
    {
        return (k, Some(v));
    }
    (arg, None)
}

pub fn take_val<'a>(
    args: &'a [String],
    i: &mut usize,
    inline: Option<&'a str>,
    prog: &str,
    flag: &str,
) -> Result<&'a str, u8> {
    if let Some(v) = inline {
        return Ok(v);
    }
    *i += 1;
    if *i >= args.len() {
        eprintln!("{prog}: {flag} requires a value. Run '{prog} --help' for usage.");
        return Err(2);
    }
    Ok(args[*i].as_str())
}

pub fn parse_byte_size(raw: &str) -> Option<usize> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let split = s
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(s.len());
    let num: usize = s[..split].parse().ok()?;
    let mult: usize = match s[split..].trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1024,
        "m" | "mb" | "mib" => 1024 * 1024,
        "g" | "gb" | "gib" => 1024 * 1024 * 1024,
        _ => return None,
    };
    num.checked_mul(mult)
}

pub fn parse_count(raw: &str) -> Option<usize> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let split = s
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(s.len());
    let num: usize = s[..split].parse().ok()?;
    if num == 0 {
        return None;
    }
    let mult: usize = match s[split..].trim().to_ascii_lowercase().as_str() {
        "" => 1,
        "k" => 1_000,
        "m" => 1_000_000,
        "g" => 1_000_000_000,
        _ => return None,
    };
    num.checked_mul(mult)
}

pub fn parse_limit_flag(
    prog: &str,
    flag: &str,
    inline: Option<&str>,
    args: &[String],
    i: &mut usize,
    parse_limits: &mut ParseLimits,
    max_md_depth: &mut usize,
) -> Option<Result<(), u8>> {
    match flag {
        "--max-nodes" => {
            let val = match take_val(args, i, inline, prog, "--max-nodes") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match parse_count(val) {
                Some(n) => {
                    parse_limits.max_nodes = n;
                    Some(Ok(()))
                }
                None => {
                    eprintln!("{prog}: invalid --max-nodes '{val}' (expected positive integer or k/m count, e.g. 2500000 or 5m)");
                    Some(Err(2))
                }
            }
        }
        "--max-depth" => {
            let val = match take_val(args, i, inline, prog, "--max-depth") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match parse_count(val) {
                Some(n) => {
                    parse_limits.max_open_depth = n;
                    Some(Ok(()))
                }
                None => {
                    eprintln!("{prog}: invalid --max-depth '{val}' (expected positive integer, e.g. 2560)");
                    Some(Err(2))
                }
            }
        }
        "--max-attrs" => {
            let val = match take_val(args, i, inline, prog, "--max-attrs") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match parse_count(val) {
                Some(n) => {
                    parse_limits.max_attrs_per_element = n;
                    Some(Ok(()))
                }
                None => {
                    eprintln!("{prog}: invalid --max-attrs '{val}' (expected positive integer, e.g. 1280)");
                    Some(Err(2))
                }
            }
        }
        "--max-md-depth" => {
            let val = match take_val(args, i, inline, prog, "--max-md-depth") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match parse_count(val) {
                Some(n) => {
                    *max_md_depth = n;
                    Some(Ok(()))
                }
                None => {
                    eprintln!("{prog}: invalid --max-md-depth '{val}' (expected positive integer, e.g. 384)");
                    Some(Err(2))
                }
            }
        }
        _ => None,
    }
}

pub fn warn_limit_hits(
    prog: &str,
    hits: LimitHits,
    parse_limits: ParseLimits,
    max_md_depth: usize,
    quiet: bool,
) {
    if quiet || !hits.any() {
        return;
    }
    if hits.max_nodes {
        eprintln!(
            "{prog}: warning: HTML parser hit --max-nodes limit ({}); remaining nodes were skipped. Raise it with --max-nodes <N>.",
            parse_limits.max_nodes
        );
    }
    if hits.max_open_depth {
        eprintln!(
            "{prog}: warning: HTML parser hit --max-depth limit ({}); deeper elements were flattened. Raise it with --max-depth <N>.",
            parse_limits.max_open_depth
        );
    }
    if hits.max_attrs_per_element {
        eprintln!(
            "{prog}: warning: HTML parser hit --max-attrs limit ({}); excess attributes on an element were ignored. Raise it with --max-attrs <N>.",
            parse_limits.max_attrs_per_element
        );
    }
    if hits.max_md_depth {
        eprintln!(
            "{prog}: warning: Markdown converter hit --max-md-depth limit ({max_md_depth}); deeply nested subtrees were flattened to text. Raise it with --max-md-depth <N>."
        );
    }
}

pub fn prog_name<'a>(raw_args: &'a [String], fallback: &'a str) -> &'a str {
    Path::new(raw_args.first().map(|s| s.as_str()).unwrap_or(fallback))
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback)
}

pub fn normalize_url_input(s: &str, allow_existing_file: bool) -> Option<String> {
    if url::is_http_url(s) {
        return Some(s.to_string());
    }
    if allow_existing_file && Path::new(s).exists() {
        return None;
    }
    if looks_like_bare_host(s) {
        let host = s.split('/').next().unwrap_or("");
        let scheme = if host == "localhost"
            || host.starts_with("localhost:")
            || host == "127.0.0.1"
            || host.starts_with("127.0.0.1:")
            || host.starts_with("[::1]")
        {
            "http"
        } else {
            "https"
        };
        return Some(format!("{scheme}://{s}"));
    }
    None
}

pub fn suggest_flag(raw: &str) -> Option<&'static str> {
    let f = raw.split('=').next().unwrap_or(raw);
    match f {
        "-O" | "--out" | "--outfile" => Some("-o / --output"),
        "--baseurl" | "--url" => Some("--base-url-for-links"),
        "--frontmatter" | "--yaml" => Some("--front-matter"),
        "--maxbytes" | "--limit" | "--max-size" => Some("--max-bytes"),
        "--no-chrome" | "--keep-chrome" => Some("--no-chrome-strip"),
        "--raw" | "--all" => Some("--full / --no-readability"),
        "--useragent" | "--ua" => Some("-A / --user-agent"),
        "--cookies" => Some("--cookie"),
        "--referrer" => Some("-e / --referer"),
        "--headers" => Some("-H / --header"),
        "--profile" => Some("--browser-profile"),
        "--silent" => Some("-q / --quiet"),
        "--version" => Some("-V / --version"),
        _ => None,
    }
}

pub fn report_unknown_opt(prog: &str, raw: &str, curl_hint: bool) {
    let tip = suggest_flag(raw)
        .map(|s| format!(" Did you mean '{s}'?"))
        .unwrap_or_default();
    let tail = if curl_hint {
        "Run 'warkdown --help' for valid options (pass '--' before raw curl flags)."
    } else {
        "Run '--help' for valid options (use '--' before filenames starting with '-')."
    };
    eprintln!("{prog}: unknown option '{raw}'.{tip} {tail}");
}

pub fn read_input_bytes(path: Option<&str>) -> Result<Vec<u8>, String> {
    match path {
        None | Some("-") => {
            let mut buf = Vec::with_capacity(64 * 1024);
            io::stdin()
                .lock()
                .read_to_end(&mut buf)
                .map_err(|e| format!("reading stdin: {e}"))?;
            Ok(buf)
        }
        Some(p) => {
            let path = Path::new(p);
            fs::read(path).map_err(|e| {
                if path.is_dir() {
                    format!(
                        "'{p}' is a directory, not an HTML file (try: for f in {p}/*.html; do warkdown \"$f\"; done)"
                    )
                } else if e.kind() == io::ErrorKind::NotFound {
                    format!(
                        "cannot open '{p}': {e} (pass an existing HTML file, a URL like https://example.com, or pipe HTML to stdin)"
                    )
                } else {
                    format!("reading '{p}': {e}")
                }
            })
        }
    }
}

fn looks_like_bare_host(s: &str) -> bool {
    if s.contains("://")
        || s.starts_with('/')
        || s.starts_with('.')
        || s.starts_with('~')
        || s.starts_with('-')
        || s.contains(' ')
    {
        return false;
    }
    let host_port = s.split(['/', '?', '#']).next().unwrap_or("");
    if host_port == "localhost"
        || host_port.starts_with("localhost:")
        || host_port == "127.0.0.1"
        || host_port.starts_with("127.0.0.1:")
        || host_port.starts_with("[::1]")
    {
        return true;
    }
    let host = host_port.split(':').next().unwrap_or("");
    let Some((label, tld)) = host.rsplit_once('.') else {
        return false;
    };
    !label.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && tld.len() >= 2
        && tld.len() <= 12
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
        && !matches!(
            tld.to_ascii_lowercase().as_str(),
            "html" | "htm" | "xhtml" | "xml" | "txt" | "md" | "markdown" | "json" | "css" | "js" | "rs" | "py" | "sh" | "nix"
        )
}

fn looks_like_output_file(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.ends_with(".md")
        || lower.ends_with(".markdown")
        || lower.ends_with(".txt")
        || lower.ends_with(".json")
        || lower.ends_with(".html")
}

pub fn warn_interactive_tty(prog: &str, cmd: &str) {
    eprintln!(
        "{prog}: stdin is an interactive terminal — expecting HTML/text on stdin, a file path, or a URL.\n\
         This is probably not what you intended. Try:\n  \
         {prog} {cmd}https://example.com\n  \
         {prog} {cmd}page.html\n  \
         curl -s https://example.com | {prog}{pipe_cmd}\n\
         Run '{prog} --help' for all options (or pass '-' to read from the terminal explicitly).",
        pipe_cmd = if cmd.is_empty() {
            String::new()
        } else {
            format!(" {}", cmd.trim_end())
        }
    );
}

pub fn write_output(prog: &str, out_path: Option<&str>, data: &[u8], quiet: bool) -> u8 {
    match out_path {
        Some(p) if p != "-" => match fs::write(p, data) {
            Ok(()) => 0,
            Err(e) => {
                if !quiet {
                    eprintln!(
                        "{prog}: failed to write '{p}': {e} (check that the parent directory exists and is writable, or omit -o for stdout)"
                    );
                }
                1
            }
        },
        _ => match io::stdout().lock().write_all(data) {
            Ok(()) => 0,
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => 0,
            Err(e) => {
                if !quiet {
                    eprintln!("{prog}: write error: {e}");
                }
                1
            }
        },
    }
}

pub fn parse_fetch_flag(
    prog: &str,
    flag: &str,
    inline: Option<&str>,
    args: &[String],
    i: &mut usize,
    opts: &mut FetchOptions,
    allow_short_cookie: bool,
) -> Option<Result<(), u8>> {
    match flag {
        "--proxy" => Some(take_val(args, i, inline, prog, "--proxy").map(|v| opts.proxy = v.to_string())),
        "--browser-profile" => {
            let val = match take_val(args, i, inline, prog, "--browser-profile") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match BrowserProfile::parse(val) {
                Some(p) => {
                    opts.browser_profile = p;
                    Some(Ok(()))
                }
                None => {
                    eprintln!(
                        "{prog}: invalid --browser-profile '{val}' (expected chrome|firefox|minimal|none)"
                    );
                    Some(Err(2))
                }
            }
        }
        "-H" | "--header" => {
            Some(take_val(args, i, inline, prog, "--header").map(|v| opts.headers.push(v.to_string())))
        }
        "-A" | "--user-agent" => {
            Some(take_val(args, i, inline, prog, "--user-agent").map(|v| opts.user_agent = Some(v.to_string())))
        }
        "--accept-language" => {
            Some(take_val(args, i, inline, prog, "--accept-language").map(|v| opts.accept_language = Some(v.to_string())))
        }
        "-e" | "--referer" => {
            Some(take_val(args, i, inline, prog, "--referer").map(|v| opts.referer = Some(v.to_string())))
        }
        "--cookie" => {
            Some(take_val(args, i, inline, prog, "--cookie").map(|v| opts.cookie = Some(v.to_string())))
        }
        "-b" if allow_short_cookie => {
            Some(take_val(args, i, inline, prog, "--cookie").map(|v| opts.cookie = Some(v.to_string())))
        }
        "--timeout" => {
            let val = match take_val(args, i, inline, prog, "--timeout") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match val.parse::<u64>() {
                Ok(n) if n > 0 => {
                    opts.timeout_secs = n;
                    Some(Ok(()))
                }
                _ => {
                    eprintln!("{prog}: invalid --timeout '{val}' (expected positive integer seconds, e.g. --timeout 60)");
                    Some(Err(2))
                }
            }
        }
        "--max-redirs" => {
            let val = match take_val(args, i, inline, prog, "--max-redirs") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match val.parse::<u32>() {
                Ok(n) => {
                    opts.max_redirs = n;
                    Some(Ok(()))
                }
                Err(_) => {
                    eprintln!("{prog}: invalid --max-redirs '{val}' (expected non-negative integer, e.g. --max-redirs 5)");
                    Some(Err(2))
                }
            }
        }
        "--max-fetch-bytes" => {
            let val = match take_val(args, i, inline, prog, "--max-fetch-bytes") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match parse_byte_size(val) {
                Some(n) if n > 0 => {
                    opts.limit = n;
                    Some(Ok(()))
                }
                _ => {
                    eprintln!("{prog}: invalid --max-fetch-bytes '{val}' (expected positive size like 80m, 128MiB)");
                    Some(Err(2))
                }
            }
        }
        "--max-header-bytes" => {
            let val = match take_val(args, i, inline, prog, "--max-header-bytes") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match parse_byte_size(val) {
                Some(n) if n > 0 => {
                    opts.max_header_bytes = n;
                    Some(Ok(()))
                }
                _ => {
                    eprintln!("{prog}: invalid --max-header-bytes '{val}' (expected positive size like 640k, 2m)");
                    Some(Err(2))
                }
            }
        }
        "--max-decompressed-bytes" => {
            let val = match take_val(args, i, inline, prog, "--max-decompressed-bytes") {
                Ok(v) => v,
                Err(c) => return Some(Err(c)),
            };
            match parse_byte_size(val) {
                Some(n) if n > 0 => {
                    opts.max_decompressed_bytes = n;
                    Some(Ok(()))
                }
                _ => {
                    eprintln!("{prog}: invalid --max-decompressed-bytes '{val}' (expected positive size like 160m, 512m)");
                    Some(Err(2))
                }
            }
        }
        _ => None,
    }
}

pub fn write_page_dir(
    prog: &str,
    outdir: &Path,
    fetched: &PageInput,
    markdown_out: &str,
    meta: &PageMeta,
    quiet: bool,
) -> u8 {
    let source_path = outdir.join(format!("source.{}", meta.kind.source_ext()));
    let json_str = meta.to_json_value().to_compact_string();
    let files: [(PathBuf, &[u8]); 3] = [
        (source_path, &fetched.body),
        (outdir.join("page.md"), markdown_out.as_bytes()),
        (outdir.join("page.json"), json_str.as_bytes()),
    ];
    for (path, bytes) in files {
        if let Err(e) = fs::write(&path, bytes) {
            eprintln!("{prog}: failed to write {}: {e}", path.display());
            return 1;
        }
    }
    if !quiet {
        eprintln!(
            "page-markdown: {} {}/{} {} bytes truncated={}",
            meta.http_status,
            meta.kind.as_str(),
            meta.rendition,
            meta.bytes,
            meta.truncated
        );
    }
    0
}

pub fn run_md(prog: &str, args: &[String], print_usage: fn(), fetcher: UrlFetcher<'_>) -> u8 {
    let mut base_url = String::new();
    let mut use_readability = true;
    let mut strip_chrome = true;
    let mut add_title = false;
    let mut emit_front_matter = false;
    let mut emit_json = false;
    let mut quiet = false;
    let mut max_bytes: Option<usize> = None;
    let mut content_type: Option<String> = None;
    let mut fetched_at: Option<String> = None;
    let mut archive_url = String::new();
    let mut output_path: Option<String> = None;
    let mut parse_limits = ParseLimits::default();
    let mut max_md_depth = DEFAULT_MAX_MD_DEPTH;
    let mut fetch_opts = FetchOptions::default();
    let mut ca_files: Vec<PathBuf> = Vec::new();
    let mut inputs: Vec<String> = Vec::new();
    let mut end_of_opts = false;

    let mut i = 0;
    while i < args.len() {
        let raw = args[i].as_str();
        if end_of_opts {
            inputs.push(raw.to_string());
            i += 1;
            continue;
        }
        if raw == "--" {
            end_of_opts = true;
            i += 1;
            continue;
        }
        let (flag, inline) = split_opt(raw);
        if let Some(res) = parse_fetch_flag(prog, flag, inline, args, &mut i, &mut fetch_opts, false) {
            if let Err(c) = res {
                return c;
            }
            i += 1;
            continue;
        }
        if let Some(res) = parse_limit_flag(prog, flag, inline, args, &mut i, &mut parse_limits, &mut max_md_depth) {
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
            "--base-url-for-links" | "--base-url" | "--base" | "-b" => {
                match take_val(args, &mut i, inline, prog, "--base-url-for-links") {
                    Ok(v) => base_url = v.to_string(),
                    Err(c) => return c,
                }
            }
            "-o" | "--output" => match take_val(args, &mut i, inline, prog, "--output") {
                Ok(v) => output_path = Some(v.to_string()),
                Err(c) => return c,
            },
            "-q" | "--quiet" => quiet = true,
            "--no-readability" | "--full" => use_readability = false,
            "--no-chrome-strip" => strip_chrome = false,
            "--title" => add_title = true,
            "--front-matter" => emit_front_matter = true,
            "--json" => emit_json = true,
            "--content-type" => match take_val(args, &mut i, inline, prog, "--content-type") {
                Ok(v) => content_type = Some(v.to_string()),
                Err(c) => return c,
            },
            "--fetched-at" => match take_val(args, &mut i, inline, prog, "--fetched-at") {
                Ok(v) => fetched_at = Some(v.to_string()),
                Err(c) => return c,
            },
            "--archive-url" => match take_val(args, &mut i, inline, prog, "--archive-url") {
                Ok(v) => archive_url = v.to_string(),
                Err(c) => return c,
            },
            "--ca-cert" => match take_val(args, &mut i, inline, prog, "--ca-cert") {
                Ok(v) => ca_files.push(PathBuf::from(v)),
                Err(c) => return c,
            },
            "--curl-bin" => match take_val(args, &mut i, inline, prog, "--curl-bin") {
                Ok(v) => fetch_opts.curl_bin = v.to_string(),
                Err(c) => return c,
            },
            "--curl-arg" => match take_val(args, &mut i, inline, prog, "--curl-arg") {
                Ok(v) => fetch_opts.curl_args.push(v.to_string()),
                Err(c) => return c,
            },
            "--max-bytes" => {
                let val = match take_val(args, &mut i, inline, prog, "--max-bytes") {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match parse_byte_size(val) {
                    Some(n) => max_bytes = Some(n),
                    None => {
                        eprintln!(
                            "{prog}: invalid --max-bytes '{val}' (expected integer bytes or size like 32k, 256KiB, 4M)"
                        );
                        return 2;
                    }
                }
            }
            arg if arg.starts_with('-') && arg != "-" => {
                report_unknown_opt(prog, raw, false);
                return 2;
            }
            other => inputs.push(other.to_string()),
        }
        i += 1;
    }

    if inputs.len() > 1 {
        if !quiet {
            if let Some(u) = normalize_url_input(&inputs[0], true)
                && inputs.len() == 2
            {
                let second = &inputs[1];
                if looks_like_output_file(second) && !Path::new(second).is_dir() {
                    eprintln!(
                        "{prog}: converts one input at a time. To save Markdown to '{second}', run:\n  \
                         {prog} {u} -o {second}\n\
                         (Or to archive page.md + page.json + source.* into a directory: {prog} page {u} <outdir>)"
                    );
                } else {
                    eprintln!(
                        "{prog}: converts one input at a time (got '{u}', '{second}').\n\
                         Did you mean:\n  \
                         {prog} page {u} {second}         (archive page.md + page.json + source.*)\n  \
                         {prog} {u} -o {second}           (save Markdown to a file)"
                    );
                }
            } else if inputs.len() == 2
                && Path::new(&inputs[0]).is_file()
                && !Path::new(&inputs[1]).exists()
                && looks_like_output_file(&inputs[1])
            {
                eprintln!(
                    "{prog}: converts one input at a time. To write output to '{}', pass -o:\n  \
                     {prog} {} -o {}",
                    inputs[1], inputs[0], inputs[1]
                );
            } else {
                eprintln!(
                    "{prog}: converts one file or URL at a time (got {} inputs).\n\
                     Try:\n  \
                     {prog} {} -o <out.md>                       (if the second argument was an output file)\n  \
                     for f in *.html; do {prog} \"$f\"; done      (to convert multiple files)\n  \
                     cat a.html b.html | {prog}                  (to concatenate and convert)",
                    inputs.len(),
                    inputs[0]
                );
            }
        }
        return 2;
    }

    if inputs.is_empty() && io::stdin().is_terminal() {
        warn_interactive_tty(prog, "");
        return 2;
    }

    let src = inputs.first().map(|s| s.as_str()).unwrap_or("-");
    let fetched = if let Some(resolved_url) = normalize_url_input(src, true) {
        match fetcher(&resolved_url, &fetch_opts, &ca_files) {
            Ok(p) => p,
            Err(e) => {
                if !quiet {
                    eprintln!("{prog}: fetch failed for '{resolved_url}': {e}");
                }
                return 1;
            }
        }
    } else {
        let bytes = match read_input_bytes(Some(src)) {
            Ok(b) => b,
            Err(e) => {
                if !quiet {
                    eprintln!("{prog}: {e}");
                }
                return 1;
            }
        };
        PageInput {
            url: base_url.clone(),
            final_url: base_url.clone(),
            status: 200,
            content_type: content_type
                .clone()
                .unwrap_or_else(|| "text/html; charset=utf-8".to_string()),
            body: bytes,
            clipped: false,
        }
    };

    let eff_base = if !base_url.is_empty() {
        base_url.as_str()
    } else {
        fetched.final_url.as_str()
    };
    let eff_ct = content_type
        .as_deref()
        .unwrap_or(fetched.content_type.as_str());

    let output = if emit_front_matter || emit_json {
        let p = PageInput {
            url: if fetched.url.is_empty() {
                eff_base.to_string()
            } else {
                fetched.url
            },
            final_url: eff_base.to_string(),
            status: fetched.status,
            content_type: eff_ct.to_string(),
            body: fetched.body,
            clipped: fetched.clipped,
        };
        let opts = RenderOptions {
            archive_url,
            fetched_at: fetched_at.unwrap_or_else(fetch::utc_now_rfc3339),
            max_bytes: max_bytes.unwrap_or(DEFAULT_MAX_BYTES),
            use_readability,
            parse_limits,
            max_md_depth,
        };
        let (md, meta) = page::render(&p, &opts);
        warn_limit_hits(prog, meta.limits_hit, parse_limits, max_md_depth, quiet);
        if emit_json {
            let obj = JsonValue::Object(vec![
                ("markdown".to_string(), JsonValue::String(md)),
                ("meta".to_string(), meta.to_json_value()),
            ]);
            format!("{}\n", obj.to_compact_string())
        } else {
            md
        }
    } else {
        let html_str = encoding::decode_cow(&fetched.body, eff_ct, true);
        let (md, hits) = crate::html_to_markdown_with_limits(
            &html_str,
            eff_base,
            use_readability,
            strip_chrome,
            add_title,
            parse_limits,
            max_md_depth,
        );
        warn_limit_hits(prog, hits, parse_limits, max_md_depth, quiet);
        if let Some(limit) = max_bytes {
            crate::markdown::bound(&md, limit).0
        } else {
            md
        }
    };

    write_output(prog, output_path.as_deref(), output.as_bytes(), quiet)
}

pub fn run_readable(prog: &str, args: &[String], print_usage: fn(), fetcher: UrlFetcher<'_>) -> u8 {
    let mut base_url = String::new();
    let mut emit_json = false;
    let mut keep_classes = false;
    let mut keep_low_confidence = true;
    let mut check_readerable = false;
    let mut quiet = false;
    let mut output_path: Option<String> = None;
    let mut parse_limits = ParseLimits::default();
    let mut max_md_depth = DEFAULT_MAX_MD_DEPTH;
    let mut fetch_opts = FetchOptions::default();
    let mut ca_files: Vec<PathBuf> = Vec::new();
    let mut inputs: Vec<String> = Vec::new();
    let mut end_of_opts = false;
    let prefix = format!("{prog} readable");

    let mut i = 0;
    while i < args.len() {
        let raw = args[i].as_str();
        if end_of_opts {
            inputs.push(raw.to_string());
            i += 1;
            continue;
        }
        if raw == "--" {
            end_of_opts = true;
            i += 1;
            continue;
        }
        let (flag, inline) = split_opt(raw);
        if let Some(res) = parse_fetch_flag(&prefix, flag, inline, args, &mut i, &mut fetch_opts, false) {
            if let Err(c) = res {
                return c;
            }
            i += 1;
            continue;
        }
        if let Some(res) = parse_limit_flag(&prefix, flag, inline, args, &mut i, &mut parse_limits, &mut max_md_depth) {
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
            "--base-url-for-links" | "--base-url" | "--base" | "-b" => {
                match take_val(args, &mut i, inline, &prefix, "--base-url-for-links") {
                    Ok(v) => base_url = v.to_string(),
                    Err(c) => return c,
                }
            }
            "-o" | "--output" => match take_val(args, &mut i, inline, &prefix, "--output") {
                Ok(v) => output_path = Some(v.to_string()),
                Err(c) => return c,
            },
            "-j" | "--json" => emit_json = true,
            "--keep-classes" => keep_classes = true,
            "-q" | "--quiet" => quiet = true,
            "--ca-cert" => match take_val(args, &mut i, inline, &prefix, "--ca-cert") {
                Ok(v) => ca_files.push(PathBuf::from(v)),
                Err(c) => return c,
            },
            "--curl-bin" => match take_val(args, &mut i, inline, &prefix, "--curl-bin") {
                Ok(v) => fetch_opts.curl_bin = v.to_string(),
                Err(c) => return c,
            },
            "--curl-arg" => match take_val(args, &mut i, inline, &prefix, "--curl-arg") {
                Ok(v) => fetch_opts.curl_args.push(v.to_string()),
                Err(c) => return c,
            },
            "--low-confidence" => match take_val(args, &mut i, inline, &prefix, "--low-confidence") {
                Ok("exit") => {
                    keep_low_confidence = false;
                    check_readerable = true;
                }
                Ok(_) => {
                    keep_low_confidence = true;
                    check_readerable = false;
                }
                Err(c) => return c,
            },
            "-p" | "--properties" => {
                if inline.is_none() {
                    i += 1;
                }
            }
            arg if arg.starts_with('-') && arg != "-" => {
                if !quiet {
                    report_unknown_opt(&prefix, raw, false);
                }
                return 2;
            }
            other => inputs.push(other.to_string()),
        }
        i += 1;
    }

    if inputs.len() > 1 {
        if !quiet {
            eprintln!(
                "{prefix}: converts one file or URL at a time (got {} inputs; use '-o <file>' for output or a shell loop for multiple files)",
                inputs.len()
            );
        }
        return 2;
    }
    if inputs.is_empty() && io::stdin().is_terminal() {
        warn_interactive_tty(prog, "readable ");
        return 2;
    }

    let (bytes, ct, resolved_base) = match inputs.first().map(|s| s.as_str()) {
        Some(u) if normalize_url_input(u, true).is_some() => {
            let resolved_url = normalize_url_input(u, true).unwrap();
            match fetcher(&resolved_url, &fetch_opts, &ca_files) {
                Ok(p) => {
                    let b = if base_url.is_empty() { p.final_url } else { base_url };
                    (p.body, p.content_type, b)
                }
                Err(e) => {
                    if !quiet {
                        eprintln!("{prefix}: fetch failed for '{resolved_url}': {e}");
                    }
                    return 1;
                }
            }
        }
        other => match read_input_bytes(other) {
            Ok(b) => (b, String::new(), base_url),
            Err(e) => {
                if !quiet {
                    eprintln!("{prefix}: {e}");
                }
                return 1;
            }
        },
    };

    let html_str = encoding::decode_cow(&bytes, &ct, true);
    let opts = ReadabilityOptions {
        base_url: resolved_base,
        keep_classes,
        char_threshold: 500,
        keep_low_confidence,
        check_readerable,
        parse_limits,
    };

    let (article_opt, hits) = readability::extract_with_report(&html_str, &opts);
    warn_limit_hits(&prefix, hits, parse_limits, max_md_depth, quiet);
    let Some(article) = article_opt else {
        if !quiet {
            eprintln!(
                "{prefix}: could not extract readable content (try '--low-confidence keep' or '{prog} --full' to convert the full document)"
            );
        }
        return 1;
    };

    let output = if emit_json {
        format!("{}\n", article.to_json_value().to_compact_string())
    } else {
        article.to_standalone_html()
    };

    write_output(&prefix, output_path.as_deref(), output.as_bytes(), quiet)
}
