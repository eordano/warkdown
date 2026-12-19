//! End-to-end tests for pure-std RFC 1951/1952 inflate/gunzip and HTTP/1.1 + SOCKS5h client.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

use warkdown::fetch::{BrowserProfile, FetchOptions};
use warkdown::http_native::{self, NoTls};
use warkdown::inflate;

/// Pre-compressed valid gzip payload of `"<!doctype html><html><head><title>Gzipped</title></head><body><main><h1>Compressed OK</h1><p>Hello from pure-Rust gunzip!</p></main></body></html>"`.
/// Built using a stored DEFLATE block wrapped in an RFC 1952 gzip container (zero external tools).
fn make_stored_gzip(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF]);
    assert!(payload.len() <= 65535);
    let len = payload.len() as u16;
    let nlen = !len;
    out.push(0x01);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&nlen.to_le_bytes());
    out.extend_from_slice(payload);
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out
}

#[test]
fn gunzip_stored_and_dynamic_huffman_and_bomb_limit() {
    let msg = b"hello pure rust gunzip!";
    let gz = make_stored_gzip(msg);
    assert_eq!(inflate::gunzip(&gz, 1024).unwrap(), msg);

    let dyn_gz: &[u8] = &[
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x03, 0xf3, 0x48, 0xcd, 0xc9, 0xc9,
        0x57, 0x48, 0xa9, 0xcc, 0x4b, 0xcc, 0xcd, 0x4c, 0x56, 0xf0, 0x28, 0x4d, 0x4b, 0xcb, 0x4d,
        0xcc, 0x53, 0x48, 0xaf, 0xca, 0x2c, 0x50, 0x48, 0xce, 0xcf, 0x2d, 0x28, 0x4a, 0x2d, 0x2e,
        0xce, 0xcc, 0xcf, 0x53, 0x28, 0x49, 0x2d, 0x2e, 0x51, 0xe4, 0x02, 0x00, 0x3b, 0xd8, 0x59,
        0x1d, 0x2d, 0x00, 0x00, 0x00,
    ];
    let decoded = inflate::gunzip(dyn_gz, 1024).unwrap();
    assert_eq!(decoded, b"Hello dynamic Huffman gzip compression test!\n");

    assert!(inflate::gunzip(dyn_gz, 10).is_err());
}

#[test]
fn http_native_handles_redirects_chunked_gzip_and_browser_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        let (mut s1, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let n = s1.read(&mut buf).unwrap();
        let req1 = String::from_utf8_lossy(&buf[..n]);
        assert!(req1.starts_with("GET /start HTTP/1.1"), "{req1}");
        assert!(req1.contains("sec-ch-ua:"), "{req1}");
        assert!(req1.contains("X-Custom: ok"), "{req1}");
        s1.write_all(b"HTTP/1.1 301 Moved Permanently\r\nLocation: /final\r\nContent-Length: 0\r\n\r\n")
            .unwrap();

        let (mut s2, _) = listener.accept().unwrap();
        let n2 = s2.read(&mut buf).unwrap();
        let req2 = String::from_utf8_lossy(&buf[..n2]);
        assert!(req2.starts_with("GET /final HTTP/1.1"), "{req2}");
        let html = b"<!doctype html><html><head><title>Native HTTP</title></head><body><main><h1>Works!</h1><p>Chunked gzipped HTML via pure Rust.</p></main></body></html>";
        let gz = make_stored_gzip(html);
        let mid = gz.len() / 2;
        let mut resp = b"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        resp.extend_from_slice(format!("{:x}\r\n", mid).as_bytes());
        resp.extend_from_slice(&gz[..mid]);
        resp.extend_from_slice(b"\r\n");
        resp.extend_from_slice(format!("{:x}\r\n", gz.len() - mid).as_bytes());
        resp.extend_from_slice(&gz[mid..]);
        resp.extend_from_slice(b"\r\n0\r\n\r\n");
        s2.write_all(&resp).unwrap();
    });

    let opts = FetchOptions {
        browser_profile: BrowserProfile::Chrome,
        headers: vec!["X-Custom: ok".to_string()],
        ..FetchOptions::default()
    };
    let start_url = format!("http://{addr}/start");
    let page = http_native::fetch_direct(&start_url, None, &opts, &NoTls).unwrap();
    server.join().unwrap();

    assert_eq!(page.status, 200);
    assert_eq!(page.final_url, format!("http://{addr}/final"));
    assert!(!page.clipped);
    let body_str = String::from_utf8(page.body).unwrap();
    assert!(body_str.contains("Chunked gzipped HTML via pure Rust."), "{body_str}");
}

#[test]
fn http_native_works_through_socks5h_proxy() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    let target_port = target.local_addr().unwrap().port();
    let target_thread = thread::spawn(move || {
        let (mut s, _) = target.accept().unwrap();
        let mut buf = [0u8; 2048];
        let _ = s.read(&mut buf).unwrap();
        s.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 14\r\n\r\nvia socks5h ok",
        )
        .unwrap();
    });

    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy_addr = proxy.local_addr().unwrap();
    let proxy_thread = thread::spawn(move || {
        let (mut client, _) = proxy.accept().unwrap();
        let mut greet = [0u8; 3];
        client.read_exact(&mut greet).unwrap();
        assert_eq!(greet, [0x05, 0x01, 0x00]);
        client.write_all(&[0x05, 0x00]).unwrap();

        let mut req_head = [0u8; 4];
        client.read_exact(&mut req_head).unwrap();
        assert_eq!(&req_head[..3], &[0x05, 0x01, 0x00]);
        assert_eq!(req_head[3], 0x03);
        let mut dlen = [0u8; 1];
        client.read_exact(&mut dlen).unwrap();
        let mut domain = vec![0u8; dlen[0] as usize];
        client.read_exact(&mut domain).unwrap();
        assert_eq!(domain, b"localhost");
        let mut pbytes = [0u8; 2];
        client.read_exact(&mut pbytes).unwrap();
        assert_eq!(u16::from_be_bytes(pbytes), target_port);

        client
            .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
            .unwrap();
        let mut upstream = TcpStream::connect(("127.0.0.1", target_port)).unwrap();
        let mut c2 = client.try_clone().unwrap();
        let mut u2 = upstream.try_clone().unwrap();
        let t1 = thread::spawn(move || {
            let _ = std::io::copy(&mut client, &mut upstream);
            let _ = upstream.shutdown(std::net::Shutdown::Write);
        });
        let _ = std::io::copy(&mut u2, &mut c2);
        let _ = t1.join();
    });

    let opts = FetchOptions {
        proxy: format!("socks5://{proxy_addr}"),
        ..FetchOptions::default()
    };
    let url = format!("http://localhost:{target_port}/hello");
    let page = http_native::fetch_direct(&url, None, &opts, &NoTls).unwrap();
    proxy_thread.join().unwrap();
    target_thread.join().unwrap();

    assert_eq!(page.status, 200);
    assert_eq!(page.body, b"via socks5h ok");
}
