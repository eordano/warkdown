//! Single-buffer HTML-to-Markdown converter, zero-Vec-churn tidy pass, and UTF-8
//! byte-bounded truncation (exact behavioral parity with `AgentMarkdown` / `markdownify`).

use crate::dom::{collapse_whitespace, Atom, Document, NodeId, NodeKind, SmallStack};

/// Wrap `text` in a Markdown code fence with enough backticks to avoid collisions.
pub fn fence(text: &str, lang: &str) -> String {
    let mut out = String::with_capacity(text.len() + lang.len() + 16);
    push_fence(text, lang, &mut out);
    out
}

fn push_fence(text: &str, lang: &str, out: &mut String) {
    let mut longest = 0usize;
    let mut run = 0usize;
    for b in text.bytes() {
        if b == b'`' {
            run += 1;
            if run > longest {
                longest = run;
            }
        } else {
            run = 0;
        }
    }
    let ticks_len = 3.max(longest + 1);
    for _ in 0..ticks_len {
        out.push('`');
    }
    out.push_str(lang);
    out.push('\n');
    out.push_str(text.trim_end());
    out.push('\n');
    for _ in 0..ticks_len {
        out.push('`');
    }
}

/// Extract language hint from `data-warkdown-lang`, or `class` on `<pre>`, its `<code>` child, or its parent.
pub fn code_language(doc: &Document, pre_id: NodeId) -> &str {
    if let Some(lang) = doc.attr_atom(pre_id, Atom::DATA_WARKDOWN_LANG)
        && !lang.is_empty() {
            return lang;
        }
    let code_child = doc.find_first_atom(pre_id, Atom::CODE);
    let parent = doc.nodes[pre_id].parent();
    for node_opt in [Some(pre_id), code_child, parent] {
        let Some(node) = node_opt else { continue };
        for cls in doc.classes(node) {
            for prefix in ["language-", "lang-", "highlight-source-"] {
                if let Some(lang) = cls.strip_prefix(prefix)
                    && !lang.is_empty() {
                        return lang;
                    }
            }
        }
    }
    ""
}

const MAX_MD_DEPTH: usize = 384;

#[derive(Clone, Copy)]
struct Ctx {
    inline: bool,
    in_pre: bool,
    list_depth: usize,
    depth: usize,
}

impl Ctx {
    fn root() -> Self {
        Self {
            inline: false,
            in_pre: false,
            list_depth: 0,
            depth: 0,
        }
    }

    #[inline]
    fn descend(self) -> Self {
        Self {
            depth: self.depth + 1,
            ..self
        }
    }
}

/// Convert a DOM subtree rooted at `root` into Markdown using a single pre-sized output buffer.
pub fn convert(doc: &Document, root: NodeId) -> String {
    let mut out = String::with_capacity(doc.nodes.len().saturating_mul(24).min(1024 * 1024));
    convert_into(doc, root, Ctx::root(), &mut out);
    out
}

fn convert_children_into(doc: &Document, parent: NodeId, ctx: Ctx, out: &mut String) {
    if ctx.depth >= MAX_MD_DEPTH {
        let txt = doc.normalized_text(parent);
        out.push_str(&txt);
        return;
    }
    let next = ctx.descend();
    let mut ch = doc.nodes[parent].first_child();
    while let Some(c) = ch {
        if !doc.nodes[c].detached {
            convert_into(doc, c, next, out);
        }
        ch = doc.nodes[c].next_sibling();
    }
}

#[inline]
fn push_normalized_inline(s: &str, out: &mut String) {
    let mut prev_ws = out.is_empty() || out.ends_with('\n') || out.ends_with(' ');
    if s.is_ascii() {
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if matches!(b, b' ' | b'\n' | b'\r' | b'\t') {
                if !prev_ws {
                    out.push(' ');
                    prev_ws = true;
                }
                i += 1;
            } else {
                let start = i;
                i += 1;
                while i < bytes.len() && !matches!(bytes[i], b' ' | b'\n' | b'\r' | b'\t') {
                    i += 1;
                }
                out.push_str(&s[start..i]);
                prev_ws = false;
            }
        }
    } else {
        for ch in s.chars() {
            if matches!(ch, ' ' | '\n' | '\r' | '\t') {
                if !prev_ws {
                    out.push(' ');
                    prev_ws = true;
                }
            } else {
                out.push(ch);
                prev_ws = false;
            }
        }
    }
}

/// Trim leading/trailing whitespace of the slice appended to `out` starting at `mark` in-place.
#[inline]
fn trim_appended_in_place(out: &mut String, mark: usize) -> bool {
    let slice = &out[mark..];
    let trimmed = slice.trim();
    if trimmed.is_empty() {
        out.truncate(mark);
        return false;
    }
    let lead = trimmed.as_ptr() as usize - slice.as_ptr() as usize;
    let tlen = trimmed.len();
    if lead > 0 {
        out.drain(mark..mark + lead);
    }
    out.truncate(mark + tlen);
    true
}

/// Collapse all whitespace runs inside `out[mark..]` in-place (zero heap allocation for <= 256 B).
fn collapse_appended_in_place(out: &mut String, mark: usize) -> bool {
    if mark >= out.len() {
        return false;
    }
    let slice = &out[mark..];
    let bytes = slice.as_bytes();
    let needs_work = bytes.first().map(|b| b.is_ascii_whitespace()).unwrap_or(false)
        || bytes.last().map(|b| b.is_ascii_whitespace()).unwrap_or(false)
        || slice.contains('\n')
        || slice.contains('\r')
        || slice.contains('\t')
        || slice.contains("  ");
    if !needs_work {
        return !slice.is_empty();
    }
    if bytes.len() <= 256 && slice.is_ascii() {
        let mut buf = [0u8; 256];
        let mut w = 0usize;
        let mut in_ws = false;
        let mut started = false;
        for &b in bytes {
            if b.is_ascii_whitespace() {
                if started {
                    in_ws = true;
                }
            } else {
                if in_ws {
                    buf[w] = b' ';
                    w += 1;
                    in_ws = false;
                }
                buf[w] = b;
                w += 1;
                started = true;
            }
        }
        out.truncate(mark);
        if w == 0 {
            return false;
        }
        if let Ok(s) = std::str::from_utf8(&buf[..w]) {
            out.push_str(s);
            return true;
        }
    }
    let collapsed = collapse_whitespace(&out[mark..]);
    out.truncate(mark);
    if collapsed.is_empty() {
        return false;
    }
    out.push_str(&collapsed);
    true
}

fn single_live_child(doc: &Document, id: NodeId) -> Option<NodeId> {
    let mut found = None;
    let mut c = doc.nodes[id].first_child();
    while let Some(cid) = c {
        if doc.is_live(cid) {
            if found.is_some() {
                return None;
            }
            found = Some(cid);
        }
        c = doc.nodes[cid].next_sibling();
    }
    found
}

fn convert_into(doc: &Document, mut id: NodeId, ctx: Ctx, out: &mut String) {
    // Collapse chains of single-child block wrappers iteratively so deeply nested
    // `<div><div>...</div></div>` trees consume O(1) call-stack frames.
    while doc.is_live(id) {
        let is_wrapper = matches!(
            doc.tag_atom(id),
            Some(
                Atom::DIV
                    | Atom::SECTION
                    | Atom::ARTICLE
                    | Atom::MAIN
                    | Atom::HEADER
                    | Atom::FOOTER
                    | Atom::FIGURE
                    | Atom::FIGCAPTION
                    | Atom::ADDRESS
                    | Atom::DETAILS
                    | Atom::SUMMARY
            )
        ) && (!doc.has_callout || doc.attr_atom(id, Atom::DATA_WARKDOWN_CALLOUT).is_none());
        if !is_wrapper {
            break;
        }
        match single_live_child(doc, id) {
            Some(only)
                if matches!(
                    doc.tag_atom(only),
                    Some(Atom::DIV | Atom::SECTION | Atom::ARTICLE | Atom::MAIN)
                ) =>
            {
                id = only;
            }
            _ => break,
        }
    }
    if !doc.is_live(id) {
        return;
    }
    match &doc.nodes[id].kind {
        NodeKind::Document => convert_children_into(doc, id, ctx, out),
        NodeKind::Comment(_) => {}
        NodeKind::Text(span) => {
            let s = doc.span_str(*span);
            if ctx.in_pre {
                out.push_str(s);
            } else {
                push_normalized_inline(s, out);
            }
        }
        NodeKind::Element(e) => {
            if doc.has_callout
                && let Some(callout_kind) = doc.attr_atom(id, Atom::DATA_WARKDOWN_CALLOUT)
            {
                convert_callout_into(doc, id, callout_kind, ctx, out);
                return;
            }
            match e.tag {
                Atom::WARKDOWN_MATH => {
                    let start = out.len();
                    doc.collect_text_into(id, "", out);
                    let display = doc.attr_atom(id, Atom::DATA_WARKDOWN_MATH) == Some("display");
                    if trim_appended_in_place(out, start) {
                        if display {
                            out.insert_str(start, "\n\n$$\n");
                            out.push_str("\n$$\n\n");
                        } else {
                            out.insert(start, '$');
                            out.push('$');
                        }
                    }
                }
                Atom::H1 | Atom::H2 | Atom::H3 | Atom::H4 | Atom::H5 | Atom::H6 => {
                    let level = match e.tag {
                        Atom::H1 => 1,
                        Atom::H2 => 2,
                        Atom::H3 => 3,
                        Atom::H4 => 4,
                        Atom::H5 => 5,
                        _ => 6,
                    };
                    let prefix_start = out.len();
                    out.push_str("\n\n");
                    for _ in 0..level {
                        out.push('#');
                    }
                    out.push(' ');
                    let content_start = out.len();
                    convert_children_into(doc, id, Ctx { inline: true, ..ctx }, out);
                    if collapse_appended_in_place(out, content_start) {
                        out.push_str("\n\n");
                    } else {
                        out.truncate(prefix_start);
                    }
                }
                Atom::P => {
                    let prefix_start = out.len();
                    out.push_str("\n\n");
                    let content_start = out.len();
                    convert_children_into(doc, id, ctx, out);
                    if trim_appended_in_place(out, content_start) {
                        out.push_str("\n\n");
                    } else {
                        out.truncate(prefix_start);
                    }
                }
                Atom::DIV
                | Atom::SECTION
                | Atom::ARTICLE
                | Atom::MAIN
                | Atom::HEADER
                | Atom::FOOTER
                | Atom::FIGURE
                | Atom::FIGCAPTION
                | Atom::ADDRESS
                | Atom::DETAILS
                | Atom::SUMMARY => {
                    if ctx.inline {
                        let start = out.len();
                        convert_children_into(doc, id, ctx, out);
                        trim_appended_in_place(out, start);
                    } else {
                        let prefix_start = out.len();
                        out.push_str("\n\n");
                        let content_start = out.len();
                        convert_children_into(doc, id, ctx, out);
                        if trim_appended_in_place(out, content_start) {
                            out.push_str("\n\n");
                        } else {
                            out.truncate(prefix_start);
                        }
                    }
                }
                Atom::BR => {
                    if ctx.inline {
                        out.push(' ');
                    } else {
                        out.push_str("  \n");
                    }
                }
                Atom::HR => out.push_str("\n\n---\n\n"),
                Atom::STRONG | Atom::B => wrap_inline_into(doc, id, "**", ctx, out),
                Atom::EM | Atom::I | Atom::CITE | Atom::VAR => {
                    wrap_inline_into(doc, id, "*", ctx, out)
                }
                Atom::DEL | Atom::S | Atom::STRIKE => wrap_inline_into(doc, id, "~~", ctx, out),
                Atom::CODE | Atom::KBD | Atom::SAMP | Atom::TT => {
                    if ctx.in_pre {
                        convert_children_into(doc, id, ctx, out);
                    } else {
                        let start = out.len();
                        doc.collect_text_into(id, "", out);
                        if out.len() > start {
                            wrap_inline_code_in_place(out, start);
                        }
                    }
                }
                Atom::PRE => {
                    let mut raw = String::new();
                    convert_children_into(doc, id, Ctx { in_pre: true, ..ctx }, &mut raw);
                    let stripped = raw.trim_matches('\n');
                    if !stripped.is_empty() {
                        let lang = code_language(doc, id);
                        out.push_str("\n\n");
                        push_fence(stripped, lang, out);
                        out.push_str("\n\n");
                    }
                }
                Atom::A => {
                    let href = doc.attr_atom(id, Atom::HREF).unwrap_or("").trim();
                    if href.is_empty() {
                        let start = out.len();
                        convert_children_into(doc, id, Ctx { inline: true, ..ctx }, out);
                        collapse_appended_in_place(out, start);
                    } else {
                        let bracket_start = out.len();
                        out.push('[');
                        let text_start = out.len();
                        convert_children_into(doc, id, Ctx { inline: true, ..ctx }, out);
                        if collapse_appended_in_place(out, text_start) {
                            out.push_str("](");
                            out.push_str(href);
                            out.push(')');
                        } else {
                            out.truncate(bracket_start);
                        }
                    }
                }
                Atom::IMG => {
                    let src = doc.attr_atom(id, Atom::SRC).unwrap_or("");
                    if !(src.starts_with("http://") || src.starts_with("https://")) {
                        return;
                    }
                    let alt_raw = doc.attr_atom(id, Atom::ALT).unwrap_or("");
                    if alt_raw.trim().is_empty() {
                        return;
                    }
                    let alt = collapse_whitespace(alt_raw);
                    if ctx.inline || src.len() > 200 {
                        out.push_str("[image: ");
                        out.push_str(&alt);
                        out.push(']');
                    } else {
                        out.push_str("![");
                        out.push_str(&alt);
                        out.push_str("](");
                        out.push_str(src);
                        out.push(')');
                    }
                }
                Atom::BLOCKQUOTE => {
                    let mut inner = String::new();
                    convert_children_into(doc, id, ctx, &mut inner);
                    let trimmed = inner.trim();
                    if !trimmed.is_empty() {
                        out.push_str("\n\n");
                        for (idx, line) in trimmed.lines().enumerate() {
                            if idx > 0 {
                                out.push('\n');
                            }
                            if line.trim().is_empty() {
                                out.push('>');
                            } else {
                                out.push_str("> ");
                                out.push_str(line);
                            }
                        }
                        out.push_str("\n\n");
                    }
                }
                Atom::UL | Atom::OL => convert_list_into(doc, id, e.tag == Atom::OL, ctx, out),
                Atom::LI => {
                    let prefix_start = out.len();
                    out.push_str("\n- ");
                    let content_start = out.len();
                    convert_children_into(doc, id, ctx, out);
                    if trim_appended_in_place(out, content_start) {
                        out.push('\n');
                    } else {
                        out.truncate(prefix_start);
                    }
                }
                Atom::DL => {
                    let prefix_start = out.len();
                    out.push_str("\n\n");
                    let content_start = out.len();
                    convert_children_into(doc, id, ctx, out);
                    if trim_appended_in_place(out, content_start) {
                        out.push_str("\n\n");
                    } else {
                        out.truncate(prefix_start);
                    }
                }
                Atom::DT => {
                    let prefix_start = out.len();
                    out.push_str("\n\n**");
                    let content_start = out.len();
                    convert_children_into(doc, id, Ctx { inline: true, ..ctx }, out);
                    if collapse_appended_in_place(out, content_start) {
                        out.push_str("**\n");
                    } else {
                        out.truncate(prefix_start);
                    }
                }
                Atom::DD => {
                    let prefix_start = out.len();
                    out.push_str(": ");
                    let content_start = out.len();
                    convert_children_into(doc, id, ctx, out);
                    if trim_appended_in_place(out, content_start) {
                        out.push('\n');
                    } else {
                        out.truncate(prefix_start);
                    }
                }
                Atom::TABLE => convert_table_into(doc, id, ctx, out),
                Atom::HEAD | Atom::TITLE => {}
                _ => convert_children_into(doc, id, ctx, out),
            }
        }
    }
}

fn wrap_inline_into(doc: &Document, id: NodeId, marker: &str, ctx: Ctx, out: &mut String) {
    let start = out.len();
    convert_children_into(doc, id, Ctx { inline: true, ..ctx }, out);
    if out.len() == start {
        return;
    }
    let slice = &out[start..];
    let trimmed = slice.trim();
    if trimmed.is_empty() {
        out.truncate(start);
        return;
    }
    let has_lead_ws = slice.starts_with(char::is_whitespace);
    let has_trail_ws = slice.ends_with(char::is_whitespace);
    trim_appended_in_place(out, start);
    if has_lead_ws {
        out.insert_str(start, marker);
        out.insert(start, ' ');
    } else {
        out.insert_str(start, marker);
    }
    out.push_str(marker);
    if has_trail_ws {
        out.push(' ');
    }
}

fn wrap_inline_code_in_place(out: &mut String, start: usize) {
    let slice = &out[start..];
    let mut max_run = 0usize;
    let mut run = 0usize;
    for b in slice.bytes() {
        if b == b'`' {
            run += 1;
            if run > max_run {
                max_run = run;
            }
        } else {
            run = 0;
        }
    }
    let pad = slice.starts_with('`') || slice.ends_with('`');
    if max_run == 0 && !pad {
        out.insert(start, '`');
        out.push('`');
        return;
    }
    let ticks_len = max_run + 1;
    let mut prefix = String::with_capacity(ticks_len + 1);
    for _ in 0..ticks_len {
        prefix.push('`');
    }
    if pad {
        prefix.push(' ');
    }
    out.insert_str(start, &prefix);
    if pad {
        out.push(' ');
    }
    for _ in 0..ticks_len {
        out.push('`');
    }
}

fn convert_list_into(doc: &Document, list_id: NodeId, ordered: bool, ctx: Ctx, out: &mut String) {
    let start_num: usize = if ordered {
        doc.attr_atom(list_id, Atom::START)
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(1)
    } else {
        1
    };

    let indent_len = ctx.list_depth * 2;
    let mut idx = start_num;
    let mut wrote_any = false;
    let list_start = out.len();

    if ctx.list_depth == 0 {
        out.push_str("\n\n");
    } else {
        out.push('\n');
    }

    let mut item_parts = String::new();
    let mut nested_parts = String::new();
    let mut sub = String::new();

    let mut ch = doc.nodes[list_id].first_child();
    while let Some(child) = ch {
        ch = doc.nodes[child].next_sibling();
        if !doc.is_live(child) || doc.tag(child) != Some("li") {
            continue;
        }

        item_parts.clear();
        nested_parts.clear();
        let mut lc = doc.nodes[child].first_child();
        while let Some(li_child) = lc {
            lc = doc.nodes[li_child].next_sibling();
            if !doc.is_live(li_child) {
                continue;
            }
            if matches!(doc.tag(li_child), Some("ul" | "ol")) {
                sub.clear();
                convert_list_into(
                    doc,
                    li_child,
                    doc.tag(li_child) == Some("ol"),
                    Ctx {
                        list_depth: ctx.list_depth + 1,
                        ..ctx
                    },
                    &mut sub,
                );
                let sub_trimmed = sub.trim_matches('\n');
                if !sub_trimmed.is_empty() {
                    if !nested_parts.is_empty() {
                        nested_parts.push('\n');
                    }
                    nested_parts.push_str(sub_trimmed);
                }
            } else {
                convert_into(
                    doc,
                    li_child,
                    Ctx {
                        list_depth: ctx.list_depth + 1,
                        ..ctx
                    },
                    &mut item_parts,
                );
            }
        }

        let item_text = item_parts.trim();
        if item_text.is_empty() && nested_parts.is_empty() {
            continue;
        }

        if wrote_any {
            out.push('\n');
        }
        wrote_any = true;

        for _ in 0..indent_len {
            out.push(' ');
        }
        let bullet_len = if ordered {
            use std::fmt::Write;
            let bstart = out.len();
            let _ = write!(out, "{idx}. ");
            idx += 1;
            out.len() - bstart
        } else {
            out.push_str("- ");
            2
        };

        let cont_indent = indent_len + bullet_len;
        for (line_i, line) in item_text.lines().enumerate() {
            if line_i > 0 {
                out.push('\n');
                let lt = line.trim();
                if !lt.is_empty() {
                    for _ in 0..cont_indent {
                        out.push(' ');
                    }
                    out.push_str(lt);
                }
            } else {
                out.push_str(line.trim());
            }
        }
        if !nested_parts.is_empty() {
            if !item_text.is_empty() {
                out.push('\n');
            }
            out.push_str(&nested_parts);
        }
    }

    if !wrote_any {
        out.truncate(list_start);
    } else if ctx.list_depth == 0 {
        out.push_str("\n\n");
    }
}

fn convert_callout_into(doc: &Document, id: NodeId, kind: &str, ctx: Ctx, out: &mut String) {
    let mut inner = String::new();
    convert_children_into(doc, id, ctx, &mut inner);
    let mut lines: Vec<&str> = inner.trim().lines().collect();
    if let Some(first) = lines.first() {
        let cleaned = first
            .trim()
            .trim_matches(|c: char| matches!(c, '*' | '#' | ':' | ' '))
            .to_ascii_uppercase();
        if cleaned == kind || cleaned == format!("!{kind}") {
            lines.remove(0);
            while lines.first().map(|l| l.trim().is_empty()).unwrap_or(false) {
                lines.remove(0);
            }
        }
    }
    if lines.is_empty() {
        return;
    }
    out.push_str("\n\n> [!");
    out.push_str(kind);
    out.push(']');
    for line in lines {
        out.push('\n');
        if line.trim().is_empty() {
            out.push('>');
        } else {
            out.push_str("> ");
            out.push_str(line);
        }
    }
    out.push_str("\n\n");
}

fn convert_table_into(doc: &Document, table_id: NodeId, ctx: Ctx, out: &mut String) {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut stack = SmallStack::<NodeId, 32>::new(0);
    let mut ch = doc.nodes[table_id].last_child();
    while let Some(c) = ch {
        stack.push(c);
        ch = doc.nodes[c].prev_sibling();
    }
    let mut tr_ids = Vec::new();
    while let Some(cur) = stack.pop() {
        if !doc.is_live(cur) {
            continue;
        }
        match doc.tag(cur) {
            Some("table") => continue,
            Some("tr") => tr_ids.push(cur),
            Some("thead" | "tbody" | "tfoot") => {
                let mut c = doc.nodes[cur].last_child();
                while let Some(child) = c {
                    stack.push(child);
                    c = doc.nodes[child].prev_sibling();
                }
            }
            _ => {}
        }
    }

    for tr in tr_ids {
        let mut cells = Vec::new();
        let mut ch = doc.nodes[tr].first_child();
        while let Some(child) = ch {
            if doc.is_live(child) && matches!(doc.tag(child), Some("td" | "th")) {
                let mut raw = String::new();
                convert_children_into(doc, child, Ctx { inline: true, ..ctx }, &mut raw);
                let mut cell = collapse_whitespace(&raw);
                if cell.contains('|') {
                    cell = cell.replace('|', "\\|");
                }
                cells.push(cell);
            }
            ch = doc.nodes[child].next_sibling();
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
    }

    if rows.is_empty() {
        return;
    }
    let col_count = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    if col_count == 0 {
        return;
    }

    out.push_str("\n\n");
    write_table_row(out, &rows[0], col_count);
    out.push('|');
    for _ in 0..col_count {
        out.push_str(" --- |");
    }
    out.push('\n');
    for row in rows.iter().skip(1) {
        write_table_row(out, row, col_count);
    }
    out.push('\n');
}

fn write_table_row(out: &mut String, cells: &[String], col_count: usize) {
    out.push('|');
    for i in 0..col_count {
        out.push(' ');
        if let Some(c) = cells.get(i) {
            out.push_str(c);
        }
        out.push_str(" |");
    }
    out.push('\n');
}

/// Write `line` into `out`, stripping empty links `[](...)` in strict O(N) time with zero allocations.
fn push_without_empty_links(line: &str, out: &mut String) {
    if !line.contains("[](") {
        out.push_str(line.trim_end());
        return;
    }
    let start = out.len();
    let mut rest = line;
    while let Some(idx) = rest.find("[](") {
        out.push_str(&rest[..idx]);
        let after = &rest[idx + 3..];
        if let Some(close) = after.find(')') {
            rest = &after[close + 1..];
        } else {
            out.push_str(&rest[idx..]);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    let rlen = out[start..].trim_end().len();
    out.truncate(start + rlen);
}

#[inline]
fn match_fence_marker(trimmed: &str) -> Option<&str> {
    let first = trimmed.as_bytes().first().copied()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = trimmed.bytes().take_while(|&b| b == first).count();
    if count >= 3 {
        Some(&trimmed[..count])
    } else {
        None
    }
}

/// Single-buffer tidy pass: collapses blank lines and strips empty links outside code fences
/// in ONE allocation.
pub fn tidy(md: &str) -> String {
    let mut out = String::with_capacity(md.len() + 1);
    let has_empty_links = md.contains("[](");
    let mut blank = 0usize;
    let mut started = false;
    let mut in_fence: Option<&str> = None;

    for raw_line in md.split('\n') {
        let raw_line = raw_line.trim_end_matches('\r');
        let stripped = raw_line.trim();
        if let Some(marker) = match_fence_marker(stripped) {
            let toggles = match in_fence {
                None => true,
                Some(open) => stripped.starts_with(open),
            };
            if toggles {
                in_fence = if in_fence.is_some() { None } else { Some(marker) };
                if started {
                    if blank > 0 {
                        out.push('\n');
                    }
                    out.push('\n');
                }
                out.push_str(raw_line.trim_end());
                started = true;
                blank = 0;
                continue;
            }
        }
        if in_fence.is_some() {
            if started {
                out.push('\n');
            }
            out.push_str(raw_line.trim_end());
            started = true;
            continue;
        }

        if !has_empty_links {
            if stripped.is_empty() {
                if started {
                    blank = 1;
                }
            } else {
                if started {
                    if blank > 0 {
                        out.push('\n');
                    }
                    out.push('\n');
                }
                out.push_str(raw_line.trim_end());
                started = true;
                blank = 0;
            }
            continue;
        }

        let line_start = out.len();
        if started {
            if blank > 0 {
                out.push('\n');
            }
            out.push('\n');
        }
        let content_start = out.len();
        push_without_empty_links(raw_line, &mut out);
        if out[content_start..].trim().is_empty() {
            out.truncate(line_start);
            if started {
                blank = 1;
            }
        } else {
            started = true;
            blank = 0;
        }
    }

    out.push('\n');
    out
}

/// Bound `text` to at most `limit` UTF-8 bytes on a line boundary, closing any open code fence.
pub fn bound(text: &str, limit: usize) -> (String, bool) {
    if text.len() <= limit {
        return (text.to_string(), false);
    }
    let note = format!(
        "\n\n[truncated: rendition exceeds {limit} bytes; the archive holds the full page]\n"
    );
    if limit < note.len() {
        let mut cut_idx = limit.min(text.len());
        while cut_idx > 0 && !text.is_char_boundary(cut_idx) {
            cut_idx -= 1;
        }
        return (text[..cut_idx].to_string(), true);
    }
    let budget = limit.saturating_sub(note.len() + 16);

    let mut cut_idx = budget.min(text.len());
    while cut_idx > 0 && !text.is_char_boundary(cut_idx) {
        cut_idx -= 1;
    }
    let mut cut = &text[..cut_idx];
    if let Some(nl) = cut.rfind('\n')
        && nl > budget / 2 {
            cut = &cut[..nl];
        }

    let mut result = String::with_capacity(cut.len() + note.len() + 16);
    result.push_str(cut);
    let mut fence_count = 0usize;
    let mut last_fence: Option<&str> = None;
    for line in cut.split('\n') {
        let trimmed = line.trim_start();
        if let Some(marker) = match_fence_marker(trimmed) {
            fence_count += 1;
            last_fence = Some(marker);
        }
    }
    if fence_count % 2 == 1
        && let Some(lf) = last_fence {
            result.push('\n');
            result.push_str(lf);
        }
    result.push_str(&note);
    (result, true)
}
