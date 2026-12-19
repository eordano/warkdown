//! End-to-end tests proving `warkdown-standalone` works with `PATH=""` (ZERO external binaries).

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::thread;

fn standalone_bin() -> &'static str {
    env!("CARGO_BIN_EXE_warkdown-standalone")
}

#[test]
fn standalone_page_and_fetch_work_with_empty_path() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        for _ in 0..3 {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.contains("X-Standalone: yes"), "{req}");
            let body = "<!doctype html><html><head><title>Zero Binaries</title></head><body><main><h1>Self Contained</h1><p>Fetched with empty PATH and zero subprocesses. See <a href=\"/next\">next</a>.</p></main></body></html>";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            s.write_all(resp.as_bytes()).unwrap();
        }
    });

    let outdir = std::env::temp_dir().join(format!("wk-standalone-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&outdir);

    // 1. `page` mode with completely cleared environment (PATH="")
    let out1 = Command::new(standalone_bin())
        .env_clear()
        .args([
            "page",
            &format!("http://{addr}/doc"),
            outdir.to_str().unwrap(),
            "-H",
            "X-Standalone: yes",
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let md = fs::read_to_string(outdir.join("page.md")).unwrap();
    assert!(md.contains("# Zero Binaries"), "{md}");
    assert!(md.contains("Fetched with empty PATH and zero subprocesses."), "{md}");
    assert!(outdir.join("page.json").is_file());
    assert!(outdir.join("source.html").is_file());
    assert!(outdir.join("headers.txt").is_file());

    // 2. `fetch` mode -> stdout Markdown, still with empty PATH=""
    let out2 = Command::new(standalone_bin())
        .env_clear()
        .args([
            "fetch",
            &format!("http://{addr}/doc"),
            "-H",
            "X-Standalone: yes",
        ])
        .output()
        .unwrap();
    assert!(
        out2.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let stdout = String::from_utf8(out2.stdout).unwrap();
    assert!(stdout.contains("# Self Contained"), "{stdout}");

    // 3. Direct bare host (`127.0.0.1:PORT/doc`, no scheme & no `fetch` subcommand) + `--header=...` + `-o FILE`
    let direct_out = outdir.join("direct.md");
    let out3 = Command::new(standalone_bin())
        .env_clear()
        .args([
            &format!("{addr}/doc"),
            "--header=X-Standalone: yes",
            "--max-bytes=16k",
            "-o",
            direct_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out3.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out3.stderr)
    );
    let direct_md = fs::read_to_string(&direct_out).unwrap();
    assert!(direct_md.contains(&format!("[next](http://{addr}/next)")), "{direct_md}");

    server.join().unwrap();
    let _ = fs::remove_dir_all(&outdir);
}
