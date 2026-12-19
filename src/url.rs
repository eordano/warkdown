//! Zero-dependency RFC 3986 URL parser and relative reference resolver.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UrlParts<'a> {
    pub scheme: Option<&'a str>,
    pub authority: Option<&'a str>,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub fragment: Option<&'a str>,
}

fn is_valid_scheme(s: &str) -> bool {
    let mut bytes = s.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_alphabetic() => {}
        _ => return false,
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

pub fn parse(input: &str) -> UrlParts<'_> {
    let s = input.trim();
    let (before_frag, fragment) = match s.find('#') {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let (before_query, query) = match before_frag.find('?') {
        Some(i) => (&before_frag[..i], Some(&before_frag[i + 1..])),
        None => (before_frag, None),
    };

    let (scheme, rest) = match before_query.find(':') {
        Some(i) if is_valid_scheme(&before_query[..i]) => {
            (Some(&before_query[..i]), &before_query[i + 1..])
        }
        _ => (None, before_query),
    };

    let (authority, path) = if let Some(after_slashes) = rest.strip_prefix("//") {
        match after_slashes.find('/') {
            Some(i) => (Some(&after_slashes[..i]), &after_slashes[i..]),
            None => (Some(after_slashes), ""),
        }
    } else {
        (None, rest)
    };

    UrlParts {
        scheme,
        authority,
        path,
        query,
        fragment,
    }
}

fn remove_dot_segments(path: &str) -> String {
    let mut input = path;
    let mut out: Vec<&str> = Vec::new();
    let mut trailing_slash = false;

    while !input.is_empty() {
        if let Some(rest) = input.strip_prefix("../") {
            input = rest;
        } else if let Some(rest) = input.strip_prefix("./") {
            input = rest;
        } else if let Some(rest) = input.strip_prefix("/./") {
            input = &input[2..];
            let _ = rest;
        } else if input == "/." {
            input = "/";
        } else if input.starts_with("/../") {
            input = &input[3..];
            out.pop();
        } else if input == "/.." {
            input = "/";
            out.pop();
        } else if input == "." || input == ".." {
            input = "";
        } else {
            let start = if input.starts_with('/') { 1 } else { 0 };
            match input[start..].find('/') {
                Some(idx) => {
                    let seg_end = start + idx;
                    out.push(&input[..seg_end]);
                    input = &input[seg_end..];
                    trailing_slash = false;
                }
                None => {
                    if input == "/" {
                        trailing_slash = true;
                    } else {
                        out.push(input);
                        trailing_slash = false;
                    }
                    input = "";
                }
            }
        }
    }

    let mut result = String::with_capacity(path.len());
    for seg in out {
        result.push_str(seg);
    }
    if trailing_slash
        && !result.ends_with('/') {
            result.push('/');
        }
    result
}

fn merge_paths(base_has_authority: bool, base_path: &str, ref_path: &str) -> String {
    if base_has_authority && base_path.is_empty() {
        let mut s = String::with_capacity(1 + ref_path.len());
        s.push('/');
        s.push_str(ref_path);
        s
    } else if let Some(last_slash) = base_path.rfind('/') {
        let mut s = String::with_capacity(last_slash + 1 + ref_path.len());
        s.push_str(&base_path[..=last_slash]);
        s.push_str(ref_path);
        s
    } else {
        ref_path.to_string()
    }
}

/// Append the RFC 3986 resolution of `reference` against `base` directly into `out`
/// (zero intermediate `String` allocations on the 99% absolute & root-relative fast paths).
pub fn resolve_into(base: &str, reference: &str, out: &mut String) {
    let r_str = reference.trim();
    if r_str.is_empty() {
        out.push_str(base.trim());
        return;
    }
    let b_str = base.trim();
    if b_str.is_empty() {
        out.push_str(r_str);
        return;
    }
    if is_http_url(r_str)
        && !r_str.contains("/./")
        && !r_str.contains("/../")
        && !r_str.ends_with("/.")
        && !r_str.ends_with("/..")
    {
        out.push_str(r_str);
        return;
    }
    if r_str.starts_with('/')
        && !r_str.starts_with("//")
        && !r_str.contains("/./")
        && !r_str.contains("/../")
        && !r_str.ends_with("/.")
        && !r_str.ends_with("/..")
        && let Some(scheme_end) = b_str.find("://") {
            let after_scheme = &b_str[scheme_end + 3..];
            let host_len = after_scheme
                .find(['/', '?', '#'])
                .unwrap_or(after_scheme.len());
            let origin = &b_str[..scheme_end + 3 + host_len];
            out.reserve(origin.len() + r_str.len());
            out.push_str(origin);
            out.push_str(r_str);
            return;
        }

    let b = parse(b_str);
    let r = parse(r_str);

    let (scheme, authority, path, query, fragment);

    if let Some(rs) = r.scheme {
        scheme = Some(rs);
        authority = r.authority;
        path = remove_dot_segments(r.path);
        query = r.query;
        fragment = r.fragment;
    } else {
        scheme = b.scheme;
        if r.authority.is_some() {
            authority = r.authority;
            path = remove_dot_segments(r.path);
            query = r.query;
        } else {
            authority = b.authority;
            if r.path.is_empty() {
                path = b.path.to_string();
                query = r.query.or(b.query);
            } else {
                if r.path.starts_with('/') {
                    path = remove_dot_segments(r.path);
                } else {
                    let merged = merge_paths(b.authority.is_some(), b.path, r.path);
                    path = remove_dot_segments(&merged);
                }
                query = r.query;
            }
        }
        fragment = r.fragment;
    }

    out.reserve(base.len() + reference.len());
    if let Some(sc) = scheme {
        out.push_str(sc);
        out.push(':');
    }
    if let Some(auth) = authority {
        out.push_str("//");
        out.push_str(auth);
    }
    out.push_str(&path);
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = fragment {
        out.push('#');
        out.push_str(f);
    }
}

/// Resolve `reference` against `base` per RFC 3986 Section 5.2 (matching Python's `urljoin`).
pub fn resolve(base: &str, reference: &str) -> String {
    let mut out = String::new();
    resolve_into(base, reference, &mut out);
    out
}

/// Extract lowercased file extension from a URL's path.
pub fn path_extension(url: &str) -> String {
    let parts = parse(url);
    let name = parts
        .path
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if name == "dockerfile" {
        return "dockerfile".to_string();
    }
    match name.rsplit_once('.') {
        Some((_, ext)) => ext.to_string(),
        None => String::new(),
    }
}

#[inline]
pub fn is_http_url(s: &str) -> bool {
    let b = s.trim_start().as_bytes();
    (b.len() >= 7 && b[..7].eq_ignore_ascii_case(b"http://"))
        || (b.len() >= 8 && b[..8].eq_ignore_ascii_case(b"https://"))
}

#[inline]
pub fn has_unsafe_scheme(href: &str) -> bool {
    let b = href.trim_start().as_bytes();
    (b.len() >= 5 && b[..5].eq_ignore_ascii_case(b"data:"))
        || (b.len() >= 11 && b[..11].eq_ignore_ascii_case(b"javascript:"))
        || (b.len() >= 9 && b[..9].eq_ignore_ascii_case(b"vbscript:"))
}

#[inline]
pub fn is_data_url(src: &str) -> bool {
    let b = src.trim_start().as_bytes();
    b.len() >= 5 && b[..5].eq_ignore_ascii_case(b"data:")
}
