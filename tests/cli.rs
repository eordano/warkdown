//! Integration tests for the `warkdown` CLI binary and additional edge cases.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use warkdown::fetch::{self, BrowserProfile, FetchOptions};
use warkdown::json;
use warkdown::readability::{self, ReadabilityOptions};

fn warkdown_bin() -> &'static str {
    env!("CARGO_BIN_EXE_warkdown")
}

#[test]
fn cli_md_stdin_to_markdown() {
    let html = r#"<!doctype html><html><head><title>CLI Test</title></head>
<body><nav><a href="/">Nav</a></nav><main><h1>Hello</h1>
<p>Visit <a href="/docs">docs</a> and run <code>cargo test</code>.</p></main></body></html>"#;

    let mut child = Command::new(warkdown_bin())
        .args(["--base", "https://example.com/app/", "--no-readability"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn warkdown");

    child
        .stdin
        .take()
        .unwrap()
        .write_all(html.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("# Hello"), "{stdout}");
    assert!(stdout.contains("[docs](https://example.com/docs)"), "{stdout}");
    assert!(stdout.contains("`cargo test`"), "{stdout}");
    assert!(!stdout.contains("Nav"), "{stdout}");
}

#[test]
fn cli_readable_html_and_json() {
    let html = r#"<!doctype html><html><head><title>Article Title | Site</title></head>
<body><nav>Menu</nav><article><h1>Article Title</h1>
<p>First long paragraph with enough words, commas, and meaningful content so readability scoring picks this article container cleanly over navigation elements.</p>
<p>Second long paragraph explaining how a single zero-dependency Rust binary replaces Python, BeautifulSoup, markdownify, and readability-cli while also compiling to WebAssembly.</p>
<pre><code class="language-go">package main</code></pre>
</article><footer>Footer</footer></body></html>"#;

    let mut child = Command::new(warkdown_bin())
        .args(["readable", "--base", "https://example.com/p", "--quiet"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(html.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("<title>Article Title</title>"), "{stdout}");
    assert!(stdout.contains("zero-dependency Rust binary"), "{stdout}");

    let mut child = Command::new(warkdown_bin())
        .args([
            "readable",
            "--base",
            "https://example.com/p",
            "--json",
            "--quiet",
            "--keep-classes",
            "--low-confidence",
            "keep",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(html.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    let parsed = json::parse(stdout.trim()).expect("valid JSON");
    assert_eq!(parsed.get("title").and_then(|v| v.as_str()), Some("Article Title"));
    assert!(parsed
        .get("html-content")
        .and_then(|v| v.as_str())
        .unwrap()
        .contains("language-go"));
}

#[test]
fn cli_page_rejects_bad_args_with_exit_2() {
    let out = Command::new(warkdown_bin())
        .args(["page", "ftp://example.com", "/tmp/warkdown-nope", ""])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));

    let out2 = Command::new(warkdown_bin())
        .args([
            "page",
            "https://example.com",
            "/tmp/warkdown-nope",
            "",
            "--max-bytes",
            "1024",
        ])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(2));
}

#[test]
fn edge_cases_deep_nesting_br_paragraphs_nested_tables_inline_imgs() {
    let deep = format!("{}<p>deep leaf</p>{}", "<div>".repeat(2000), "</div>".repeat(2000));
    let md = warkdown::html_to_markdown(&deep, "", false, false, false);
    assert!(md.contains("deep leaf"));

    let br_blog = r#"<html><head><title>Essay</title></head><body><div class="post">
First paragraph of an old-school essay, separated by double line breaks instead of p tags, with plenty of prose and commas so scoring works.<br><br>
Second paragraph after double br, continuing the narrative with more details, examples, and commentary for readability extraction.
</div></body></html>"#;
    let art = readability::extract(br_blog, &ReadabilityOptions::default()).expect("extract br essay");
    assert!(art.html_content.contains("First paragraph"));
    assert!(art.html_content.contains("Second paragraph"));

    let nested_tables = r#"<html><body><main>
<table><tr><td><p>Intro</p>
<table><tr><th>K</th><th>V</th></tr><tr><td>a</td><td>b</td></tr></table>
</td></tr></table></main></body></html>"#;
    let md_tables = warkdown::html_to_markdown(nested_tables, "", false, true, false);
    assert!(md_tables.contains("Intro"), "{md_tables}");
    assert!(md_tables.contains("| K | V |\n| --- | --- |\n| a | b |"), "{md_tables}");

    let long_url = format!("https://example.com/{}.png", "x".repeat(210));
    let imgs = format!(
        r#"<html><body><main><a href="/go"><img src="https://example.com/a.png" alt="Go"></a>
<img src="{long_url}" alt="BigURL"></main></body></html>"#
    );
    let md_imgs = warkdown::html_to_markdown(&imgs, "https://example.com", false, true, false);
    assert!(md_imgs.contains("[[image: Go]](https://example.com/go)"), "{md_imgs}");
    assert!(md_imgs.contains("[image: BigURL]"), "{md_imgs}");

    let misc = r#"<html><head><base href="https://docs.example.com/v2/"></head><body><main>
<blockquote><p>Quoted line</p></blockquote>
<ol start="5"><li>Fifth</li><li>Sixth</li></ol>
<p>Use <code>`tick`</code> and <a href="api.html">API</a>.</p>
<hr>
</main></body></html>"#;
    let md_misc = warkdown::html_to_markdown(misc, "https://example.com/", false, true, false);
    assert!(md_misc.contains("> Quoted line"), "{md_misc}");
    assert!(md_misc.contains("5. Fifth\n6. Sixth"), "{md_misc}");
    assert!(md_misc.contains("`` `tick` ``"), "{md_misc}");
    assert!(md_misc.contains("[API](https://docs.example.com/v2/api.html)"), "{md_misc}");
    assert!(md_misc.contains("---"), "{md_misc}");
}

#[test]
fn browser_profiles_headers_overrides_and_curl_passthrough() {
    let chrome = FetchOptions::default();
    let ch_headers = fetch::effective_headers(&chrome);
    assert!(ch_headers.iter().any(|(k, _)| k == "sec-ch-ua"));
    assert!(ch_headers
        .iter()
        .any(|(k, v)| k == "Sec-Fetch-Site" && v == "none"));
    assert!(ch_headers.iter().any(|(k, _)| k == "Accept-Language"));

    let mut custom = FetchOptions {
        browser_profile: BrowserProfile::Chrome,
        referer: Some("https://news.ycombinator.com/".to_string()),
        accept_language: Some("es-AR,es;q=0.9,en;q=0.8".to_string()),
        cookie: Some("session=abc123".to_string()),
        headers: vec![
            "sec-ch-ua-platform: \"macOS\"".to_string(),
            "Upgrade-Insecure-Requests:".to_string(),
            "X-Custom-Token: 42".to_string(),
        ],
        curl_args: vec!["--http2".to_string(), "--tlsv1.3".to_string()],
        proxy: "socks5://127.0.0.1:1080".to_string(),
        ..FetchOptions::default()
    };
    let eff = fetch::effective_headers(&custom);
    assert!(eff
        .iter()
        .any(|(k, v)| k == "Sec-Fetch-Site" && v == "cross-site"));
    assert!(eff
        .iter()
        .any(|(k, v)| k == "sec-ch-ua-platform" && v == "\"macOS\""));
    assert!(eff
        .iter()
        .any(|(k, v)| k == "Accept-Language" && v == "es-AR,es;q=0.9,en;q=0.8"));
    assert!(eff
        .iter()
        .any(|(k, v)| k == "X-Custom-Token" && v == "42"));
    assert!(!eff
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("Upgrade-Insecure-Requests")));

    let args = fetch::build_curl_args("https://example.com/x", Path::new("/tmp/h.txt"), &custom);
    assert!(args.windows(2).any(|w| w == ["-b", "session=abc123"]));
    assert!(args
        .windows(2)
        .any(|w| w == ["-x", "socks5h://127.0.0.1:1080"]));
    assert!(args.contains(&"--http2".to_string()));
    assert!(args.contains(&"--tlsv1.3".to_string()));

    custom.browser_profile = BrowserProfile::Firefox;
    let ff = fetch::effective_headers(&FetchOptions {
        browser_profile: BrowserProfile::Firefox,
        ..FetchOptions::default()
    });
    assert!(!ff.iter().any(|(k, _)| k.starts_with("sec-ch-ua")));
    assert!(ff.iter().any(|(k, v)| k == "User-Agent" && v.contains("Firefox/")));

    let none = fetch::effective_headers(&FetchOptions {
        browser_profile: BrowserProfile::None,
        headers: vec!["X-Only: yes".to_string()],
        ..FetchOptions::default()
    });
    assert_eq!(none, vec![("X-Only".to_string(), "yes".to_string())]);
}

#[test]
fn cli_page_forwards_headers_cookies_and_raw_curl_args() {
    let dir = std::env::temp_dir().join(format!("warkdown-curl-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let mock_curl = dir.join("mock-curl.sh");
    let args_log = dir.join("captured-args.txt");
    let script = format!(
        "#!/bin/sh\n\
         set -eu\n\
         printf '%s\\n' \"$@\" > \"{}\"\n\
         hdr_file=\"\"\n\
         while [ $# -gt 0 ]; do\n\
           if [ \"$1\" = \"-D\" ]; then hdr_file=\"$2\"; shift 2; continue; fi\n\
           shift\n\
         done\n\
         printf 'HTTP/2 200\\r\\ncontent-type: text/html; charset=utf-8\\r\\n\\r\\n' > \"$hdr_file\"\n\
         printf '<!doctype html><html><head><title>Impersonated</title></head><body><main><h1>Browser OK</h1><p>Content fetched with custom headers.</p></main></body></html>'\n",
        args_log.display()
    );
    fs::write(&mock_curl, script).unwrap();
    let mut perms = fs::metadata(&mock_curl).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&mock_curl, perms).unwrap();

    let outdir = dir.join("out");
    let out = Command::new(warkdown_bin())
        .args([
            "page",
            "https://example.com/protected",
            outdir.to_str().unwrap(),
            "socks5://127.0.0.1:1080",
            "--no-browser",
            "--browser-profile",
            "chrome",
            "-H",
            "X-Test: hello",
            "-e",
            "https://google.com/",
            "-b",
            "cf_clearance=xyz",
            "--curl-bin",
            mock_curl.to_str().unwrap(),
            "--curl-arg",
            "--http2",
            "--",
            "--tlsv1.3",
            "--ciphers",
            "TLS_AES_128_GCM_SHA256",
        ])
        .output()
        .unwrap();

    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let captured = fs::read_to_string(&args_log).unwrap();
    assert!(captured.contains("X-Test: hello"), "{captured}");
    assert!(captured.contains("Referer: https://google.com/"), "{captured}");
    assert!(captured.contains("Sec-Fetch-Site: cross-site"), "{captured}");
    assert!(captured.contains("cf_clearance=xyz"), "{captured}");
    assert!(captured.contains("socks5h://127.0.0.1:1080"), "{captured}");
    assert!(captured.contains("--http2"), "{captured}");
    assert!(captured.contains("--tlsv1.3"), "{captured}");
    assert!(captured.contains("TLS_AES_128_GCM_SHA256"), "{captured}");

    let md = fs::read_to_string(outdir.join("page.md")).unwrap();
    assert!(md.contains("# Impersonated"), "{md}");
    assert!(md.contains("Content fetched with custom headers."), "{md}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_intuitive_flags_multifile_output_broken_pipe_and_direct_url() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    let dir = std::env::temp_dir().join(format!("wk-ux-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let f1 = dir.join("a.html");
    let f2 = dir.join("b.html");
    let dash_file = dir.join("-weird.html");
    let out_file = dir.join("out.md");
    fs::write(&f1, "<main><h1>First</h1><p>Go <a href=\"/one\">one</a>.</p></main>").unwrap();
    fs::write(&f2, "<main><h1>Second</h1><p>Go <a href=\"/two\">two</a>.</p></main>").unwrap();
    fs::write(&dash_file, "<main><h1>Dash</h1><p>Leading dash file.</p></main>").unwrap();

    // --flag=value, human byte suffix, and -o output
    let res = Command::new(warkdown_bin())
        .args([
            "--base=https://example.com",
            "--max-bytes=16k",
            "-o",
            out_file.to_str().unwrap(),
            f1.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(res.status.success(), "stderr: {}", String::from_utf8_lossy(&res.stderr));
    let written = fs::read_to_string(&out_file).unwrap();
    assert!(written.contains("[one](https://example.com/one)"), "{written}");

    // Multiple files rejected with exit 2 and helpful alternatives (-o / loop / cat)
    let res_multi = Command::new(warkdown_bin())
        .args([f1.to_str().unwrap(), f2.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(res_multi.status.code(), Some(2));
    let multi_err = String::from_utf8_lossy(&res_multi.stderr);
    assert!(multi_err.contains("one file or URL at a time"), "{multi_err}");
    assert!(multi_err.contains("cat "), "{multi_err}");
    assert!(multi_err.contains("-o <out.md>"), "{multi_err}");

    // URL + second arg suggests `-o` or `page URL OUTDIR`
    let res_url2 = Command::new(warkdown_bin())
        .args(["https://example.com", "./out"])
        .output()
        .unwrap();
    assert_eq!(res_url2.status.code(), Some(2));
    let url2_err = String::from_utf8_lossy(&res_url2.stderr);
    assert!(url2_err.contains("warkdown page https://example.com ./out"), "{url2_err}");
    assert!(url2_err.contains("-o ./out"), "{url2_err}");

    // `--` end-of-options allows filenames starting with `-`
    let res_dash = Command::new(warkdown_bin())
        .args(["--", dash_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(res_dash.status.success(), "stderr: {}", String::from_utf8_lossy(&res_dash.stderr));
    assert!(String::from_utf8_lossy(&res_dash.stdout).contains("Leading dash file."));

    // `readable` rejects >1 input file cleanly instead of silently ignoring earlier files
    let res_multi_rd = Command::new(warkdown_bin())
        .args(["readable", f1.to_str().unwrap(), f2.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(res_multi_rd.status.code(), Some(2));

    // BrokenPipe exits 0 with empty stderr when downstream reader closes stdout early
    let big_html = format!("<main>{}</main>", "<p>Repeated paragraph content for pipe test.</p>\n".repeat(4000));
    let mut child = Command::new(warkdown_bin())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(big_html.as_bytes()).unwrap();
    }
    drop(child.stdout.take());
    let pipe_out = child.wait_with_output().unwrap();
    assert!(pipe_out.status.success(), "stderr: {}", String::from_utf8_lossy(&pipe_out.stderr));
    assert!(pipe_out.stderr.is_empty(), "unexpected stderr: {}", String::from_utf8_lossy(&pipe_out.stderr));

    // Direct URL auto-fetch (`warkdown URL`, `warkdown fetch URL`, `warkdown readable URL`) + `--proxy` on `page`
    let mock_curl = dir.join("mock-curl.sh");
    let args_log = dir.join("curl-args.txt");
    let script = format!(
        "#!/bin/sh\n\
         printf '%s\\n' \"$@\" > \"{}\"\n\
         hdr_file=\"\"\n\
         while [ $# -gt 0 ]; do\n\
           if [ \"$1\" = \"-D\" ]; then hdr_file=\"$2\"; shift 2; continue; fi\n\
           shift\n\
         done\n\
         printf 'HTTP/2 200\\r\\ncontent-type: text/html; charset=utf-8\\r\\n\\r\\n' > \"$hdr_file\"\n\
         printf '<!doctype html><html><head><title>Direct URL</title></head><body><article><h1>Direct URL</h1><p>Read <a href=\"/docs\">the docs</a> for complete details on direct URL fetching in warkdown CLI pipelines.</p><p>Second paragraph ensures readability scores this article cleanly without needing extra flags.</p></article></body></html>'\n",
        args_log.display()
    );
    fs::write(&mock_curl, script).unwrap();
    let mut perms = fs::metadata(&mock_curl).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&mock_curl, perms).unwrap();

    for sub in [&[][..], &["fetch"][..]] {
        let mut cmd = Command::new(warkdown_bin());
        cmd.args(sub).args([
            "https://example.com/post",
            "--curl-bin",
            mock_curl.to_str().unwrap(),
        ]);
        let u = cmd.output().unwrap();
        assert!(u.status.success(), "stderr: {}", String::from_utf8_lossy(&u.stderr));
        let s = String::from_utf8(u.stdout).unwrap();
        assert!(s.contains("[the docs](https://example.com/docs)"), "{s}");
    }

    let rd_url = Command::new(warkdown_bin())
        .args([
            "readable",
            "https://example.com/post",
            "--json",
            "--curl-bin",
            mock_curl.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(rd_url.status.success(), "stderr: {}", String::from_utf8_lossy(&rd_url.stderr));
    let rd_s = String::from_utf8(rd_url.stdout).unwrap();
    assert!(rd_s.contains("\"title\":\"Direct URL\""), "{rd_s}");

    let page_out = dir.join("page-proxy");
    let pg = Command::new(warkdown_bin())
        .args([
            "page",
            "https://example.com/post",
            page_out.to_str().unwrap(),
            "--proxy=socks5://127.0.0.1:1080",
            "--max-bytes=32k",
            "--no-browser",
            "--curl-bin",
            mock_curl.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(pg.status.success(), "stderr: {}", String::from_utf8_lossy(&pg.stderr));
    assert!(fs::read_to_string(&args_log).unwrap().contains("socks5h://127.0.0.1:1080"));

    // Bare domain (`warkdown example.com/post`) auto-prepends https:// and fetches cleanly
    let bare_url_fetch = Command::new(warkdown_bin())
        .args([
            "example.com/post",
            "--curl-bin",
            mock_curl.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        bare_url_fetch.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&bare_url_fetch.stderr)
    );
    assert!(
        String::from_utf8(bare_url_fetch.stdout)
            .unwrap()
            .contains("[the docs](https://example.com/docs)")
    );

    // Existing input file + nonexistent `.md` second arg specifically suggests `-o`
    let file_and_md = Command::new(warkdown_bin())
        .args([f1.to_str().unwrap(), dir.join("result.md").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(file_and_md.status.code(), Some(2));
    let fm_err = String::from_utf8_lossy(&file_and_md.stderr);
    assert!(fm_err.contains("pass -o:"), "{fm_err}");

    // Directory input explains why it failed and gives the shell loop
    let dir_in = Command::new(warkdown_bin()).arg(&dir).output().unwrap();
    assert_eq!(dir_in.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&dir_in.stderr).contains("is a directory"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_error_messages_guide_the_user() {
    // Bare domain + second arg auto-detects URL and suggests `page https://...` and `-o`
    let bare2 = Command::new(warkdown_bin())
        .args(["example.com/article", "./out"])
        .output()
        .unwrap();
    assert_eq!(bare2.status.code(), Some(2));
    let err = String::from_utf8_lossy(&bare2.stderr);
    assert!(err.contains("warkdown page https://example.com/article ./out"), "{err}");

    // Flag typo suggests the real flag
    let typo = Command::new(warkdown_bin())
        .arg("--frontmatter")
        .output()
        .unwrap();
    assert_eq!(typo.status.code(), Some(2));
    let err = String::from_utf8_lossy(&typo.stderr);
    assert!(err.contains("Did you mean '--front-matter'?"), "{err}");

    // Unknown option points to --help and `--`
    let bad_opt = Command::new(warkdown_bin())
        .arg("--bogus")
        .output()
        .unwrap();
    assert_eq!(bad_opt.status.code(), Some(2));
    let err = String::from_utf8_lossy(&bad_opt.stderr);
    assert!(err.contains("--help") && err.contains("'--'"), "{err}");

    // Bad --max-bytes explains accepted size suffixes
    let bad_sz = Command::new(warkdown_bin())
        .args(["--max-bytes=nope"])
        .output()
        .unwrap();
    assert_eq!(bad_sz.status.code(), Some(2));
    let err = String::from_utf8_lossy(&bad_sz.stderr);
    assert!(err.contains("32k"), "{err}");

    // `page` with local file suggests `warkdown <file>`
    let bad_url = Command::new(warkdown_bin())
        .args(["page", "local.html", "/tmp/wk-unused"])
        .output()
        .unwrap();
    assert_eq!(bad_url.status.code(), Some(2));
    let err = String::from_utf8_lossy(&bad_url.stderr);
    assert!(err.contains("warkdown local.html"), "{err}");

    // `page` with too-small --max-bytes explains minimum
    let tiny = Command::new(warkdown_bin())
        .args(["page", "https://example.com", "/tmp/wk-unused", "--max-bytes=100"])
        .output()
        .unwrap();
    assert_eq!(tiny.status.code(), Some(2));
    let err = String::from_utf8_lossy(&tiny.stderr);
    assert!(err.contains("8192"), "{err}");

    // `page` with missing OUTDIR suggests `warkdown URL`
    let missing_out = Command::new(warkdown_bin())
        .args(["page", "https://example.com"])
        .output()
        .unwrap();
    assert_eq!(missing_out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&missing_out.stderr);
    assert!(err.contains("warkdown URL"), "{err}");
}

#[test]
fn cli_auto_detects_canonical_and_og_url_and_supports_base_url_for_links() {
    // 1. Piped HTML with <link rel="canonical"> resolves relative links & images with zero flags
    let canonical_html = r#"<!doctype html><html><head>
<link rel="canonical" href="https://docs.example.org/guides/start">
</head><body><main><p>See <a href="/api">API</a> and <img src="/img/arch.png" alt="Arch">.</p></main></body></html>"#;
    let mut child = Command::new(warkdown_bin())
        .arg("--no-readability")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(canonical_html.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let md = String::from_utf8(out.stdout).unwrap();
    assert!(md.contains("[API](https://docs.example.org/api)"), "{md}");
    assert!(md.contains("![Arch](https://docs.example.org/img/arch.png)"), "{md}");

    // 2. Piped HTML with <meta property="og:url"> resolves relative links & images with zero flags
    let og_html = r#"<!doctype html><html><head>
<meta property="og:url" content="https://blog.example.net/posts/hello">
</head><body><main><p>Read <a href="next">Next</a>.</p></main></body></html>"#;
    let mut child2 = Command::new(warkdown_bin())
        .arg("--no-readability")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child2.stdin.take().unwrap().write_all(og_html.as_bytes()).unwrap();
    let out2 = child2.wait_with_output().unwrap();
    assert!(out2.status.success());
    let md2 = String::from_utf8(out2.stdout).unwrap();
    assert!(md2.contains("[Next](https://blog.example.net/posts/next)"), "{md2}");

    // 3. Explicit --base-url-for-links overrides auto-detected canonical URL
    let mut child3 = Command::new(warkdown_bin())
        .args(["--no-readability", "--base-url-for-links", "https://override.example/v2/"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child3.stdin.take().unwrap().write_all(canonical_html.as_bytes()).unwrap();
    let out3 = child3.wait_with_output().unwrap();
    assert!(out3.status.success());
    let md3 = String::from_utf8(out3.stdout).unwrap();
    assert!(md3.contains("[API](https://override.example/api)"), "{md3}");
}
