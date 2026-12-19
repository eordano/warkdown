use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};

use crate::encoding;
use crate::fetch::{self, BrowserProfile, FetchOptions};
use crate::json::JsonValue;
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
        "--base-url" | "--baseurl" | "--url" => Some("--base"),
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
        match flag {
            "-h" | "--help" => {
                print_usage();
                return 0;
            }
            "-b" | "--base" => match take_val(args, &mut i, inline, prog, "--base") {
                Ok(v) => base_url = v.to_string(),
                Err(c) => return c,
            },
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
        };
        let (md, meta) = page::render(&p, &opts);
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
        let md = crate::html_to_markdown(
            &html_str,
            eff_base,
            use_readability,
            strip_chrome,
            add_title,
        );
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
        match flag {
            "-h" | "--help" => {
                print_usage();
                return 0;
            }
            "-b" | "--base" => match take_val(args, &mut i, inline, &prefix, "--base") {
                Ok(v) => base_url = v.to_string(),
                Err(c) => return c,
            },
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
    };

    let Some(article) = readability::extract(&html_str, &opts) else {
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
