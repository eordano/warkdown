//! Compact flat-arena DOM (`Copy` 44-byte `Node`, 20-byte `AttrEntry`, 8-byte `Atom`,
//! contiguous `text_buf`, O(1)-space intrusive tree traversal, zero per-node heap allocations).

pub type NodeId = usize;

/// Small inline-buffered stack to avoid heap allocations during DOM traversals.
pub struct SmallStack<T: Copy, const N: usize = 32> {
    inline: [T; N],
    len: usize,
    overflow: Vec<T>,
}

impl<T: Copy, const N: usize> SmallStack<T, N> {
    #[inline]
    pub fn new(zero: T) -> Self {
        Self {
            inline: [zero; N],
            len: 0,
            overflow: Vec::new(),
        }
    }

    #[inline]
    pub fn push(&mut self, val: T) {
        if self.len < N {
            self.inline[self.len] = val;
            self.len += 1;
        } else {
            self.overflow.push(val);
        }
    }

    #[inline]
    pub fn last(&self) -> Option<&T> {
        if let Some(v) = self.overflow.last() {
            return Some(v);
        }
        if self.len > 0 {
            Some(&self.inline[self.len - 1])
        } else {
            None
        }
    }

    #[inline]
    pub fn pop(&mut self) -> Option<T> {
        if let Some(v) = self.overflow.pop() {
            return Some(v);
        }
        if self.len > 0 {
            self.len -= 1;
            Some(self.inline[self.len])
        } else {
            None
        }
    }
}

pub const NO_ATTR: u32 = u32::MAX;
pub const NO_NODE: u32 = u32::MAX;

/// Compact 4-byte optional `NodeId` (`u32::MAX` == `None`), shrinking `Node` by 60 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptNode(u32);

impl OptNode {
    pub const NONE: Self = Self(NO_NODE);

    #[inline]
    pub const fn some(id: NodeId) -> Self {
        Self(id as u32)
    }

    #[inline]
    pub const fn from_option(opt: Option<NodeId>) -> Self {
        match opt {
            Some(id) => Self(id as u32),
            None => Self::NONE,
        }
    }

    #[inline]
    pub const fn get(self) -> Option<NodeId> {
        if self.0 == NO_NODE {
            None
        } else {
            Some(self.0 as NodeId)
        }
    }

    #[inline]
    pub const fn is_some(self) -> bool {
        self.0 != NO_NODE
    }

    #[inline]
    pub fn take(&mut self) -> Option<NodeId> {
        let out = self.get();
        self.0 = NO_NODE;
        out
    }
}

/// Compact 8-byte slice handle into `Document::text_buf`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextSpan {
    pub start: u32,
    pub len: u32,
}

impl TextSpan {
    pub const EMPTY: Self = Self { start: 0, len: 0 };

    #[inline]
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
}

/// 8-byte `Copy`, zero-`Drop` interned tag/attribute name.
/// - `a == u32::MAX`: index `b` into `STATIC_ATOMS`.
/// - otherwise: `TextSpan { start: a, len: b }` into `Document::text_buf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Atom {
    a: u32,
    b: u32,
}

impl Atom {
    #[inline]
    const fn from_static(idx: u32) -> Self {
        Self { a: u32::MAX, b: idx }
    }

    #[inline]
    const fn from_span(span: TextSpan) -> Self {
        Self {
            a: span.start,
            b: span.len,
        }
    }
}

macro_rules! define_static_atoms {
    ( $( $name:ident = $lit:literal ),+ $(,)? ) => {
        #[repr(u32)]
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        enum StaticAtomIdx {
            $( $name, )+
        }

        const STATIC_ATOMS: &[&str] = &[ $( $lit, )+ ];

        impl Atom {
            $( pub const $name: Atom = Atom::from_static(StaticAtomIdx::$name as u32); )+
        }

        #[inline]
        fn lookup_static_atom(s: &str) -> Option<u32> {
            match s {
                $( $lit => Some(StaticAtomIdx::$name as u32), )+
                _ => None,
            }
        }
    };
}

define_static_atoms! {
    A = "a",
    ABBR = "abbr",
    ADDRESS = "address",
    ALT = "alt",
    ALTTEXT = "alttext",
    ANNOTATION = "annotation",
    AREA = "area",
    ARIA_HIDDEN = "aria-hidden",
    ARIA_LABEL = "aria-label",
    ARTICLE = "article",
    ASIDE = "aside",
    AUDIO = "audio",
    B = "b",
    BASE = "base",
    BDO = "bdo",
    BLOCKQUOTE = "blockquote",
    BODY = "body",
    BORDER = "border",
    BR = "br",
    BUTTON = "button",
    CANVAS = "canvas",
    CAPTION = "caption",
    CHARSET = "charset",
    CITE = "cite",
    CLASS = "class",
    CODE = "code",
    COL = "col",
    COLGROUP = "colgroup",
    COLSPAN = "colspan",
    CONTENT = "content",
    DATA = "data",
    DATA_ACTUALSRC = "data-actualsrc",
    DATA_CALLOUT = "data-callout",
    DATA_CODE_LANG = "data-code-lang",
    DATA_LANG = "data-lang",
    DATA_LANGUAGE = "data-language",
    DATA_LATEX = "data-latex",
    DATA_LAZY_SRC = "data-lazy-src",
    DATA_MATH = "data-math",
    DATA_NOSNIPPET = "data-nosnippet",
    DATA_ORIGINAL = "data-original",
    DATA_ROLE = "data-role",
    DATA_SRC = "data-src",
    DATA_SRCSET = "data-srcset",
    DATA_SYNTAX = "data-syntax",
    DATA_TESTID = "data-testid",
    DATA_WARKDOWN_CALLOUT = "data-warkdown-callout",
    DATA_WARKDOWN_LANG = "data-warkdown-lang",
    DATA_WARKDOWN_MATH = "data-warkdown-math",
    DD = "dd",
    DEL = "del",
    DETAILS = "details",
    DFN = "dfn",
    DIALOG = "dialog",
    DIR = "dir",
    DISPLAY = "display",
    DIV = "div",
    DL = "dl",
    DT = "dt",
    EM = "em",
    EMBED = "embed",
    ENCODING = "encoding",
    FIELDSET = "fieldset",
    FIGCAPTION = "figcaption",
    FIGURE = "figure",
    FONT = "font",
    FOOTER = "footer",
    FORM = "form",
    H1 = "h1",
    H2 = "h2",
    H3 = "h3",
    H4 = "h4",
    H5 = "h5",
    H6 = "h6",
    HEAD = "head",
    HEADER = "header",
    HEIGHT = "height",
    HGROUP = "hgroup",
    HIDDEN = "hidden",
    HR = "hr",
    HREF = "href",
    HTML = "html",
    HTTP_EQUIV = "http-equiv",
    I = "i",
    ID = "id",
    IFRAME = "iframe",
    IMG = "img",
    INPUT = "input",
    INS = "ins",
    ITEMPROP = "itemprop",
    ITEMTYPE = "itemtype",
    KBD = "kbd",
    LABEL = "label",
    LANG = "lang",
    LEGEND = "legend",
    LI = "li",
    LINK = "link",
    LOADING = "loading",
    MAIN = "main",
    MARK = "mark",
    MATH = "math",
    MENU = "menu",
    META = "meta",
    MJX_CONTAINER = "mjx-container",
    NAME = "name",
    NAV = "nav",
    NOEMBED = "noembed",
    NOFRAMES = "noframes",
    NOSCRIPT = "noscript",
    OBJECT = "object",
    OL = "ol",
    OPTGROUP = "optgroup",
    OPTION = "option",
    P = "p",
    PARAM = "param",
    PICTURE = "picture",
    PRE = "pre",
    PROPERTY = "property",
    Q = "q",
    REL = "rel",
    ROLE = "role",
    ROWSPAN = "rowspan",
    S = "s",
    SAMP = "samp",
    SCRIPT = "script",
    SECTION = "section",
    SELECT = "select",
    SEMANTICS = "semantics",
    SMALL = "small",
    SOURCE = "source",
    SPAN = "span",
    SRC = "src",
    SRCSET = "srcset",
    START = "start",
    STRIKE = "strike",
    STRONG = "strong",
    STYLE = "style",
    SUB = "sub",
    SUMMARY = "summary",
    SUP = "sup",
    SVG = "svg",
    TABLE = "table",
    TARGET = "target",
    TBODY = "tbody",
    TD = "td",
    TEMPLATE = "template",
    TEXTAREA = "textarea",
    TFOOT = "tfoot",
    TH = "th",
    THEAD = "thead",
    TIME = "time",
    TITLE = "title",
    TR = "tr",
    TRACK = "track",
    TT = "tt",
    TYPE = "type",
    U = "u",
    UL = "ul",
    VALUE = "value",
    VAR = "var",
    VIDEO = "video",
    WARKDOWN_MATH = "warkdown-math",
    WBR = "wbr",
    WIDTH = "width",
    XMP = "xmp",
}

/// 20-byte `Copy`, zero-`Drop` intrusively linked attribute stored in `Document::attrs`.
#[derive(Debug, Clone, Copy)]
pub struct AttrEntry {
    pub key: Atom,
    pub val: TextSpan,
    pub next: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct ElementData {
    pub tag: Atom,
    pub first_attr: u32,
    pub last_attr: u32,
}

#[derive(Debug, Clone, Copy)]
pub enum NodeKind {
    Document,
    Element(ElementData),
    Text(TextSpan),
    Comment(TextSpan),
}

/// 44-byte `Copy`, zero-`Drop` DOM node (2.9x smaller than `Option<usize>` + `Cow` layout).
#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub kind: NodeKind,
    parent_raw: OptNode,
    first_child_raw: OptNode,
    last_child_raw: OptNode,
    prev_sibling_raw: OptNode,
    next_sibling_raw: OptNode,
    pub detached: bool,
}

impl Node {
    #[inline]
    pub const fn parent(&self) -> Option<NodeId> {
        self.parent_raw.get()
    }

    #[inline]
    pub const fn first_child(&self) -> Option<NodeId> {
        self.first_child_raw.get()
    }

    #[inline]
    pub const fn last_child(&self) -> Option<NodeId> {
        self.last_child_raw.get()
    }

    #[inline]
    pub const fn prev_sibling(&self) -> Option<NodeId> {
        self.prev_sibling_raw.get()
    }

    #[inline]
    pub const fn next_sibling(&self) -> Option<NodeId> {
        self.next_sibling_raw.get()
    }
}

/// Records which configurable safety limits were reached while parsing/converting a document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LimitHits {
    pub max_open_depth: bool,
    pub max_nodes: bool,
    pub max_attrs_per_element: bool,
    pub max_md_depth: bool,
}

impl LimitHits {
    #[inline]
    pub fn any(self) -> bool {
        self.max_open_depth
            || self.max_nodes
            || self.max_attrs_per_element
            || self.max_md_depth
    }

    #[inline]
    pub fn merge(&mut self, other: Self) {
        self.max_open_depth |= other.max_open_depth;
        self.max_nodes |= other.max_nodes;
        self.max_attrs_per_element |= other.max_attrs_per_element;
        self.max_md_depth |= other.max_md_depth;
    }

    pub fn names(self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.max_nodes {
            out.push("max_nodes");
        }
        if self.max_open_depth {
            out.push("max_depth");
        }
        if self.max_attrs_per_element {
            out.push("max_attrs");
        }
        if self.max_md_depth {
            out.push("max_md_depth");
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct Document {
    pub nodes: Vec<Node>,
    pub text_buf: String,
    pub attrs: Vec<AttrEntry>,
    pub root: NodeId,
    pub head: Option<NodeId>,
    pub has_math_hint: bool,
    pub has_table: bool,
    pub has_br: bool,
    pub has_base: bool,
    pub has_comment: bool,
    pub has_meta: bool,
    pub has_ld_json: bool,
    pub has_body_meta_or_ldjson: bool,
    pub has_callout: bool,
    pub body_text_upper_bound: usize,
    pub max_depth_seen: usize,
    pub limits_hit: LimitHits,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    pub fn new() -> Self {
        Self::with_capacity(32)
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self::with_capacities(cap, cap * 16, cap / 2)
    }

    pub fn with_capacity_for_html(html_len: usize, max_nodes: usize) -> Self {
        let cap = max_nodes.max(1);
        let est_nodes = (html_len / 20 + 32).min(cap).max(1);
        let est_text = (html_len + (html_len / 4).min(256 * 1024) + 1024).min(16 * 1024 * 1024);
        let est_attrs = (html_len / 48 + 16).min(cap).max(1);
        Self::with_capacities(est_nodes, est_text, est_attrs)
    }

    fn with_capacities(node_cap: usize, text_cap: usize, attr_cap: usize) -> Self {
        let mut nodes = Vec::with_capacity(node_cap);
        nodes.push(Node {
            kind: NodeKind::Document,
            parent_raw: OptNode::NONE,
            first_child_raw: OptNode::NONE,
            last_child_raw: OptNode::NONE,
            prev_sibling_raw: OptNode::NONE,
            next_sibling_raw: OptNode::NONE,
            detached: false,
        });
        Self {
            nodes,
            text_buf: String::with_capacity(text_cap),
            attrs: Vec::with_capacity(attr_cap),
            root: 0,
            head: None,
            has_math_hint: false,
            has_table: false,
            has_br: false,
            has_base: false,
            has_comment: false,
            has_meta: false,
            has_ld_json: false,
            has_body_meta_or_ldjson: false,
            has_callout: false,
            body_text_upper_bound: 0,
            max_depth_seen: 0,
            limits_hit: LimitHits::default(),
        }
    }

    #[inline]
    pub fn span_str(&self, span: TextSpan) -> &str {
        if span.len == 0 {
            return "";
        }
        let start = span.start as usize;
        let end = start + span.len as usize;
        &self.text_buf[start..end]
    }

    #[inline]
    pub fn atom_str(&self, atom: Atom) -> &str {
        if atom.a == u32::MAX {
            STATIC_ATOMS[atom.b as usize]
        } else {
            self.span_str(TextSpan {
                start: atom.a,
                len: atom.b,
            })
        }
    }

    /// Zero-allocation case-insensitive interning into `Atom` (even for unknown custom tags/attrs!).
    #[inline]
    pub fn intern_atom(&mut self, raw: &str) -> Atom {
        if let Some(idx) = lookup_static_atom(raw) {
            return Atom::from_static(idx);
        }
        if !raw.bytes().any(|b| b.is_ascii_uppercase()) {
            let span = self.push_span(raw);
            return Atom::from_span(span);
        }
        if raw.len() <= 64 {
            let mut buf = [0u8; 64];
            let len = raw.len();
            for (dst, &src) in buf[..len].iter_mut().zip(raw.as_bytes()) {
                *dst = src.to_ascii_lowercase();
            }
            if let Ok(lower) = std::str::from_utf8(&buf[..len]) {
                if let Some(idx) = lookup_static_atom(lower) {
                    return Atom::from_static(idx);
                }
                let span = self.push_span(lower);
                return Atom::from_span(span);
            }
        }
        let lower = raw.to_ascii_lowercase();
        if let Some(idx) = lookup_static_atom(&lower) {
            Atom::from_static(idx)
        } else {
            let span = self.push_span(&lower);
            Atom::from_span(span)
        }
    }

    #[inline]
    pub fn push_span(&mut self, s: &str) -> TextSpan {
        if s.is_empty() {
            return TextSpan::EMPTY;
        }
        let start = self.text_buf.len();
        self.text_buf.push_str(s);
        let len = self.text_buf.len() - start;
        TextSpan {
            start: start as u32,
            len: len as u32,
        }
    }

    #[inline]
    pub fn alloc(&mut self, kind: NodeKind) -> NodeId {
        let id = self.nodes.len();
        self.nodes.push(Node {
            kind,
            parent_raw: OptNode::NONE,
            first_child_raw: OptNode::NONE,
            last_child_raw: OptNode::NONE,
            prev_sibling_raw: OptNode::NONE,
            next_sibling_raw: OptNode::NONE,
            detached: false,
        });
        id
    }

    #[inline]
    pub fn alloc_element(&mut self, tag: &'static str, attrs: &[(&'static str, &str)]) -> NodeId {
        let tag_atom = self.intern_atom(tag);
        let mut first = NO_ATTR;
        let mut last = NO_ATTR;
        for &(k, v) in attrs {
            let key = self.intern_atom(k);
            let val = self.push_span(v);
            let idx = self.attrs.len() as u32;
            self.attrs.push(AttrEntry {
                key,
                val,
                next: NO_ATTR,
            });
            if first == NO_ATTR {
                first = idx;
            } else {
                self.attrs[last as usize].next = idx;
            }
            last = idx;
        }
        self.alloc(NodeKind::Element(ElementData {
            tag: tag_atom,
            first_attr: first,
            last_attr: last,
        }))
    }

    #[inline]
    pub fn alloc_element_raw(&mut self, tag: Atom, first_attr: u32, last_attr: u32) -> NodeId {
        self.alloc(NodeKind::Element(ElementData {
            tag,
            first_attr,
            last_attr,
        }))
    }

    #[inline]
    pub fn alloc_text(&mut self, text: &str) -> NodeId {
        let span = self.push_span(text);
        self.alloc(NodeKind::Text(span))
    }

    #[inline]
    pub fn alloc_comment(&mut self, text: &str) -> NodeId {
        let span = self.push_span(text);
        self.alloc(NodeKind::Comment(span))
    }

    #[inline]
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id]
    }

    #[inline]
    pub fn is_live(&self, id: NodeId) -> bool {
        !self.nodes[id].detached
    }

    #[inline]
    pub fn tag(&self, id: NodeId) -> Option<&str> {
        match self.nodes[id].kind {
            NodeKind::Element(e) => Some(self.atom_str(e.tag)),
            _ => None,
        }
    }

    #[inline]
    pub fn tag_atom(&self, id: NodeId) -> Option<Atom> {
        match self.nodes[id].kind {
            NodeKind::Element(e) => Some(e.tag),
            _ => None,
        }
    }

    #[inline]
    pub fn has_attrs(&self, id: NodeId) -> bool {
        match self.nodes[id].kind {
            NodeKind::Element(e) => e.first_attr != NO_ATTR,
            _ => false,
        }
    }

    #[inline]
    pub fn attr_atom(&self, id: NodeId, target: Atom) -> Option<&str> {
        if let NodeKind::Element(e) = self.nodes[id].kind {
            let mut cur = e.first_attr;
            while cur != NO_ATTR {
                let entry = self.attrs[cur as usize];
                if entry.key == target {
                    return Some(self.span_str(entry.val));
                }
                cur = entry.next;
            }
        }
        None
    }

    #[inline]
    pub fn is_element(&self, id: NodeId) -> bool {
        matches!(self.nodes[id].kind, NodeKind::Element(_))
    }

    #[inline]
    pub fn is_comment(&self, id: NodeId) -> bool {
        matches!(self.nodes[id].kind, NodeKind::Comment(_))
    }

    #[inline]
    pub fn text_data(&self, id: NodeId) -> Option<&str> {
        match self.nodes[id].kind {
            NodeKind::Text(span) => Some(self.span_str(span)),
            _ => None,
        }
    }

    #[inline]
    pub fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        if let NodeKind::Element(e) = self.nodes[id].kind {
            let mut cur = e.first_attr;
            if cur == NO_ATTR {
                return None;
            }
            if let Some(static_idx) = lookup_static_atom(name) {
                let target = Atom::from_static(static_idx);
                while cur != NO_ATTR {
                    let entry = self.attrs[cur as usize];
                    if entry.key == target {
                        return Some(self.span_str(entry.val));
                    }
                    cur = entry.next;
                }
                return None;
            }
            while cur != NO_ATTR {
                let entry = self.attrs[cur as usize];
                if self.atom_str(entry.key) == name {
                    return Some(self.span_str(entry.val));
                }
                cur = entry.next;
            }
        }
        None
    }

    #[inline]
    pub fn has_attr(&self, id: NodeId, name: &str) -> bool {
        self.attr(id, name).is_some()
    }

    pub fn attr_count(&self, id: NodeId) -> usize {
        let mut n = 0;
        if let NodeKind::Element(e) = self.nodes[id].kind {
            let mut cur = e.first_attr;
            while cur != NO_ATTR {
                n += 1;
                cur = self.attrs[cur as usize].next;
            }
        }
        n
    }

    pub fn set_attr(&mut self, id: NodeId, name: &'static str, value: impl AsRef<str>) {
        let span = self.push_span(value.as_ref());
        let (first, last) = match self.nodes[id].kind {
            NodeKind::Element(e) => (e.first_attr, e.last_attr),
            _ => return,
        };
        let key = self.intern_atom(name);
        let mut cur = first;
        while cur != NO_ATTR {
            let entry = self.attrs[cur as usize];
            if entry.key == key || self.atom_str(entry.key) == name {
                self.attrs[cur as usize].val = span;
                return;
            }
            cur = entry.next;
        }
        let idx = self.attrs.len() as u32;
        self.attrs.push(AttrEntry {
            key,
            val: span,
            next: NO_ATTR,
        });
        if first == NO_ATTR {
            if let NodeKind::Element(e) = &mut self.nodes[id].kind {
                e.first_attr = idx;
                e.last_attr = idx;
            }
        } else {
            self.attrs[last as usize].next = idx;
            if let NodeKind::Element(e) = &mut self.nodes[id].kind {
                e.last_attr = idx;
            }
        }
    }

    pub fn remove_attr(&mut self, id: NodeId, name: &str) {
        self.retain_attrs(id, |k| k != name);
    }

    /// Resolve a specific `AttrEntry` URL directly into `self.text_buf` with zero heap alloc for <= 512 B.
    pub fn resolve_attr_entry_url(&mut self, entry_idx: u32, base: &str) {
        let val_span = self.attrs[entry_idx as usize].val;
        let trimmed = self.span_str(val_span).trim();
        let start = self.text_buf.len();
        if trimmed.len() <= 512 {
            let mut buf = [0u8; 512];
            let len = trimmed.len();
            buf[..len].copy_from_slice(trimmed.as_bytes());
            let ref_str = std::str::from_utf8(&buf[..len]).unwrap_or("");
            crate::url::resolve_into(base, ref_str, &mut self.text_buf);
        } else {
            let owned = trimmed.to_string();
            crate::url::resolve_into(base, &owned, &mut self.text_buf);
        }
        let new_len = self.text_buf.len() - start;
        self.attrs[entry_idx as usize].val = TextSpan {
            start: start as u32,
            len: new_len as u32,
        };
    }

    /// Resolve an element's existing URL attribute (`href`/`src`) directly into `self.text_buf`
    /// with zero heap allocation for URLs <= 512 bytes.
    pub fn resolve_attr_url(&mut self, id: NodeId, name: &str, base: &str) {
        let first = match self.nodes[id].kind {
            NodeKind::Element(e) => e.first_attr,
            _ => return,
        };
        let target = lookup_static_atom(name).map(Atom::from_static);
        let mut cur = first;
        while cur != NO_ATTR {
            let entry = self.attrs[cur as usize];
            let matched = match target {
                Some(t) => entry.key == t,
                None => self.atom_str(entry.key) == name,
            };
            if matched {
                self.resolve_attr_entry_url(cur, base);
                return;
            }
            cur = entry.next;
        }
    }

    pub fn retain_attrs(&mut self, id: NodeId, mut keep: impl FnMut(&str) -> bool) {
        let first = match self.nodes[id].kind {
            NodeKind::Element(e) => e.first_attr,
            _ => return,
        };
        if first == NO_ATTR {
            return;
        }
        let mut new_first = NO_ATTR;
        let mut new_last = NO_ATTR;
        let mut cur = first;
        while cur != NO_ATTR {
            let entry = self.attrs[cur as usize];
            let next = entry.next;
            let k_str = if entry.key.a == u32::MAX {
                STATIC_ATOMS[entry.key.b as usize]
            } else {
                &self.text_buf[entry.key.a as usize..(entry.key.a + entry.key.b) as usize]
            };
            if keep(k_str) {
                self.attrs[cur as usize].next = NO_ATTR;
                if new_first == NO_ATTR {
                    new_first = cur;
                } else {
                    self.attrs[new_last as usize].next = cur;
                }
                new_last = cur;
            }
            cur = next;
        }
        if let NodeKind::Element(e) = &mut self.nodes[id].kind {
            e.first_attr = new_first;
            e.last_attr = new_last;
        }
    }

    #[inline]
    pub fn rename(&mut self, id: NodeId, new_tag: &'static str) {
        let atom = self.intern_atom(new_tag);
        self.rename_atom(id, atom);
    }

    #[inline]
    pub fn rename_atom(&mut self, id: NodeId, atom: Atom) {
        if let NodeKind::Element(e) = &mut self.nodes[id].kind {
            e.tag = atom;
        }
    }

    pub fn classes(&self, id: NodeId) -> impl Iterator<Item = &str> {
        self.attr_atom(id, Atom::CLASS)
            .unwrap_or("")
            .split_ascii_whitespace()
    }

    /// O(1)-space pre-order advance within `root`'s subtree.
    #[inline]
    pub fn next_in_subtree(&self, id: NodeId, root: NodeId, descend: bool) -> Option<NodeId> {
        if descend
            && let Some(ch) = self.nodes[id].first_child() {
                return Some(ch);
            }
        self.next_after_subtree(id, root)
    }

    /// O(1)-space advance skipping `p`'s subtree, climbing up to `root`.
    #[inline]
    pub fn next_after_subtree(&self, mut p: NodeId, root: NodeId) -> Option<NodeId> {
        while p != root {
            if let Some(sib) = self.nodes[p].next_sibling() {
                return Some(sib);
            }
            p = self.nodes[p].parent()?;
        }
        None
    }

    /// Unlink a node from its parent/siblings without marking its subtree detached.
    pub fn unlink(&mut self, id: NodeId) {
        let parent = self.nodes[id].parent_raw.take();
        let prev = self.nodes[id].prev_sibling_raw.take();
        let next = self.nodes[id].next_sibling_raw.take();
        let next_opt = OptNode::from_option(next);
        let prev_opt = OptNode::from_option(prev);

        if let Some(p) = prev {
            self.nodes[p].next_sibling_raw = next_opt;
        } else if let Some(par) = parent {
            self.nodes[par].first_child_raw = next_opt;
        }

        if let Some(n) = next {
            self.nodes[n].prev_sibling_raw = prev_opt;
        } else if let Some(par) = parent {
            self.nodes[par].last_child_raw = prev_opt;
        }
    }

    /// Append `child` as the last child of `parent` (unlinking from any previous parent first).
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        if self.nodes[child].parent_raw.is_some() {
            self.unlink(child);
        }
        self.nodes[child].parent_raw = OptNode::some(parent);
        self.nodes[child].detached = false;
        let last = self.nodes[parent].last_child();
        self.nodes[child].prev_sibling_raw = OptNode::from_option(last);
        self.nodes[child].next_sibling_raw = OptNode::NONE;
        if let Some(l) = last {
            self.nodes[l].next_sibling_raw = OptNode::some(child);
        } else {
            self.nodes[parent].first_child_raw = OptNode::some(child);
        }
        self.nodes[parent].last_child_raw = OptNode::some(child);
    }

    /// Insert `new_node` immediately before `reference` (which must have a parent).
    pub fn insert_before(&mut self, reference: NodeId, new_node: NodeId) {
        let Some(parent) = self.nodes[reference].parent() else {
            return;
        };
        if self.nodes[new_node].parent_raw.is_some() {
            self.unlink(new_node);
        }
        let prev = self.nodes[reference].prev_sibling();
        self.nodes[new_node].parent_raw = OptNode::some(parent);
        self.nodes[new_node].detached = false;
        self.nodes[new_node].prev_sibling_raw = OptNode::from_option(prev);
        self.nodes[new_node].next_sibling_raw = OptNode::some(reference);
        self.nodes[reference].prev_sibling_raw = OptNode::some(new_node);
        if let Some(p) = prev {
            self.nodes[p].next_sibling_raw = OptNode::some(new_node);
        } else {
            self.nodes[parent].first_child_raw = OptNode::some(new_node);
        }
    }

    /// Detach a node and mark its entire subtree detached (O(1) space, zero allocation).
    pub fn decompose(&mut self, id: NodeId) {
        if self.nodes[id].detached {
            return;
        }
        self.unlink(id);
        self.nodes[id].detached = true;
        let mut cur = self.nodes[id].first_child();
        while let Some(n) = cur {
            self.nodes[n].detached = true;
            cur = self.next_in_subtree(n, id, true);
        }
    }

    /// Replace `id` with its children in its parent (equivalent to BeautifulSoup `unwrap()`).
    pub fn unwrap_node(&mut self, id: NodeId) {
        if self.nodes[id].detached {
            return;
        }
        let Some(parent) = self.nodes[id].parent() else {
            return;
        };
        let first = self.nodes[id].first_child_raw.take();
        let last = self.nodes[id].last_child_raw.take();
        let prev = self.nodes[id].prev_sibling_raw.take();
        let next = self.nodes[id].next_sibling_raw.take();
        self.nodes[id].parent_raw = OptNode::NONE;
        self.nodes[id].detached = true;

        if let (Some(f), Some(l)) = (first, last) {
            let mut cur = Some(f);
            while let Some(c) = cur {
                self.nodes[c].parent_raw = OptNode::some(parent);
                cur = self.nodes[c].next_sibling();
            }
            self.nodes[f].prev_sibling_raw = OptNode::from_option(prev);
            if let Some(p) = prev {
                self.nodes[p].next_sibling_raw = OptNode::some(f);
            } else {
                self.nodes[parent].first_child_raw = OptNode::some(f);
            }
            self.nodes[l].next_sibling_raw = OptNode::from_option(next);
            if let Some(n) = next {
                self.nodes[n].prev_sibling_raw = OptNode::some(l);
            } else {
                self.nodes[parent].last_child_raw = OptNode::some(l);
            }
        } else {
            if let Some(p) = prev {
                self.nodes[p].next_sibling_raw = OptNode::from_option(next);
            } else {
                self.nodes[parent].first_child_raw = OptNode::from_option(next);
            }
            if let Some(n) = next {
                self.nodes[n].prev_sibling_raw = OptNode::from_option(prev);
            } else {
                self.nodes[parent].last_child_raw = OptNode::from_option(prev);
            }
        }
    }

    pub fn children(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.nodes[id].first_child();
        while let Some(c) = cur {
            if !self.nodes[c].detached {
                out.push(c);
            }
            cur = self.nodes[c].next_sibling();
        }
        out
    }

    /// Collect all live descendants in pre-order (excluding `root` itself).
    pub fn descendants(&self, root: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            let live = !self.nodes[id].detached;
            if live {
                out.push(id);
            }
            cur = self.next_in_subtree(id, root, live);
        }
        out
    }

    /// Short-circuiting O(1)-space check whether any live descendant of `root` has a tag in `tags`.
    pub fn has_descendant_tag(&self, root: NodeId, tags: &[&str]) -> bool {
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            let live = !self.nodes[id].detached;
            if live
                && let Some(t) = self.tag(id)
                    && tags.contains(&t) {
                        return true;
                    }
            cur = self.next_in_subtree(id, root, live);
        }
        false
    }

    /// Short-circuiting O(1)-space check whether any live descendant of `root` has a tag `Atom` in `tags`.
    pub fn has_descendant_atom(&self, root: NodeId, tags: &[Atom]) -> bool {
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            if self.nodes[id].detached {
                cur = self.next_after_subtree(id, root);
                continue;
            }
            if let NodeKind::Element(e) = self.nodes[id].kind {
                if tags.contains(&e.tag) {
                    return true;
                }
                cur = self.next_in_subtree(id, root, true);
            } else {
                cur = self.next_after_subtree(id, root);
            }
        }
        false
    }

    /// Short-circuiting O(1)-space check whether `root` contains any non-whitespace text.
    pub fn has_non_whitespace_text(&self, root: NodeId) -> bool {
        if self.nodes[root].detached {
            return false;
        }
        if let NodeKind::Text(span) = self.nodes[root].kind {
            return has_non_ws(self.span_str(span));
        }
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            if self.nodes[id].detached {
                cur = self.next_after_subtree(id, root);
                continue;
            }
            match self.nodes[id].kind {
                NodeKind::Text(span) => {
                    if has_non_ws(self.span_str(span)) {
                        return true;
                    }
                    cur = self.next_after_subtree(id, root);
                }
                NodeKind::Document | NodeKind::Element(_) => {
                    cur = self.next_in_subtree(id, root, true);
                }
                NodeKind::Comment(_) => {
                    cur = self.next_after_subtree(id, root);
                }
            }
        }
        false
    }

    /// O(depth), zero-allocation check whether the last non-empty text node under `root` ends with `byte`.
    pub fn ends_with_byte(&self, root: NodeId, byte: u8) -> bool {
        if self.nodes[root].detached {
            return false;
        }
        let mut cur = self.nodes[root].last_child();
        while let Some(id) = cur {
            if !self.nodes[id].detached {
                match self.nodes[id].kind {
                    NodeKind::Text(span) => {
                        let s = self.span_str(span);
                        if !s.is_empty() {
                            return s.as_bytes()[s.len() - 1] == byte;
                        }
                    }
                    NodeKind::Document | NodeKind::Element(_) => {
                        if let Some(ch) = self.nodes[id].last_child() {
                            cur = Some(ch);
                            continue;
                        }
                    }
                    NodeKind::Comment(_) => {}
                }
            }
            let mut next = None;
            let mut p = id;
            while p != root {
                if let Some(prev) = self.nodes[p].prev_sibling() {
                    next = Some(prev);
                    break;
                }
                match self.nodes[p].parent() {
                    Some(par) => p = par,
                    None => break,
                }
            }
            cur = next;
        }
        false
    }

    pub fn find_first_tag(&self, root: NodeId, tag: &str) -> Option<NodeId> {
        if let Some(idx) = lookup_static_atom(tag) {
            return self.find_first_atom(root, Atom::from_static(idx));
        }
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            let live = !self.nodes[id].detached;
            if live && self.tag(id) == Some(tag) {
                return Some(id);
            }
            cur = self.next_in_subtree(id, root, live);
        }
        None
    }

    /// Return true if any live element in `root` reaches nesting depth >= `max_depth`.
    pub fn subtree_depth_exceeds(&self, root: NodeId, max_depth: usize) -> bool {
        if self.max_depth_seen < max_depth && self.nodes.len() <= max_depth {
            return false;
        }
        let mut depth = 0usize;
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            if !self.nodes[id].detached
                && let NodeKind::Element(_) = self.nodes[id].kind
                && let Some(ch) = self.nodes[id].first_child()
            {
                depth += 1;
                if depth >= max_depth {
                    return true;
                }
                cur = Some(ch);
                continue;
            }
            let mut next = None;
            let mut p = id;
            while p != root {
                if let Some(sib) = self.nodes[p].next_sibling() {
                    next = Some(sib);
                    break;
                }
                match self.nodes[p].parent() {
                    Some(par) => {
                        p = par;
                        if p != root {
                            depth = depth.saturating_sub(1);
                        }
                    }
                    None => break,
                }
            }
            cur = next;
        }
        false
    }

    pub fn find_first_atom(&self, root: NodeId, tag: Atom) -> Option<NodeId> {
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            if self.nodes[id].detached {
                cur = self.next_after_subtree(id, root);
                continue;
            }
            if let NodeKind::Element(e) = self.nodes[id].kind {
                if e.tag == tag {
                    return Some(id);
                }
                cur = self.next_in_subtree(id, root, true);
            } else {
                cur = self.next_after_subtree(id, root);
            }
        }
        None
    }

    /// Return the HTML `<body>` element only when its parent is `<html>`, `<head>`, or `self.root`
    /// (handles malformed nested `<html><head>...<html><body>` while avoiding nested `<BODY>`
    /// tags inside non-HTML XML documents like `<GUIDE><STYLEPOINT><BODY>`).
    pub fn find_html_body(&self) -> Option<NodeId> {
        let mut cur = self.nodes[self.root].first_child();
        while let Some(id) = cur {
            if self.nodes[id].detached {
                cur = self.next_after_subtree(id, self.root);
                continue;
            }
            if let NodeKind::Element(e) = self.nodes[id].kind {
                if e.tag == Atom::BODY {
                    let parent_ok = match self.nodes[id].parent() {
                        None => true,
                        Some(p) if p == self.root => true,
                        Some(p) => matches!(self.tag_atom(p), Some(Atom::HTML | Atom::HEAD)),
                    };
                    if parent_ok {
                        return Some(id);
                    }
                }
                cur = self.next_in_subtree(id, self.root, true);
            } else {
                cur = self.next_after_subtree(id, self.root);
            }
        }
        None
    }

    pub fn find_first_by_attr(&self, root: NodeId, attr_name: &str, value: &str) -> Option<NodeId> {
        let static_attr = lookup_static_atom(attr_name).map(Atom::from_static);
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            if self.nodes[id].detached {
                cur = self.next_after_subtree(id, root);
                continue;
            }
            if let NodeKind::Element(e) = self.nodes[id].kind {
                if e.first_attr != NO_ATTR {
                    let hit = match static_attr {
                        Some(a) => self.attr_atom(id, a) == Some(value),
                        None => self.attr(id, attr_name) == Some(value),
                    };
                    if hit {
                        return Some(id);
                    }
                }
                cur = self.next_in_subtree(id, root, true);
            } else {
                cur = self.next_after_subtree(id, root);
            }
        }
        None
    }

    pub fn has_ancestor_tag(&self, id: NodeId, tags: &[&str]) -> bool {
        let mut cur = self.nodes[id].parent();
        while let Some(p) = cur {
            if let Some(t) = self.tag(p)
                && tags.contains(&t) {
                    return true;
                }
            cur = self.nodes[p].parent();
        }
        false
    }

    #[inline]
    pub fn has_ancestor_atom(&self, id: NodeId, tags: &[Atom]) -> bool {
        let mut cur = self.nodes[id].parent();
        while let Some(p) = cur {
            if let NodeKind::Element(e) = self.nodes[p].kind
                && tags.contains(&e.tag) {
                    return true;
                }
            cur = self.nodes[p].parent();
        }
        false
    }

    /// Concatenate all text nodes under `root`, joining text nodes with `sep`.
    pub fn collect_text(&self, root: NodeId, sep: &str) -> String {
        let mut out = String::new();
        self.collect_text_into(root, sep, &mut out);
        out
    }

    #[inline]
    fn walk_text(&self, root: NodeId, skip_hidden: bool, mut on_text: impl FnMut(&str)) {
        if self.nodes[root].detached {
            return;
        }
        if let NodeKind::Text(span) = self.nodes[root].kind {
            if !skip_hidden {
                on_text(self.span_str(span));
            }
            return;
        }
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            if self.nodes[id].detached {
                cur = self.next_after_subtree(id, root);
                continue;
            }
            match self.nodes[id].kind {
                NodeKind::Text(span) => {
                    on_text(self.span_str(span));
                    cur = self.next_after_subtree(id, root);
                }
                NodeKind::Element(e)
                    if skip_hidden
                        && matches!(
                            e.tag,
                            Atom::SCRIPT
                                | Atom::STYLE
                                | Atom::NOSCRIPT
                                | Atom::TEMPLATE
                                | Atom::SVG
                        ) =>
                {
                    cur = self.next_after_subtree(id, root);
                }
                NodeKind::Document | NodeKind::Element(_) => {
                    cur = self.next_in_subtree(id, root, true);
                }
                NodeKind::Comment(_) => {
                    cur = self.next_after_subtree(id, root);
                }
            }
        }
    }

    pub fn collect_text_into(&self, root: NodeId, sep: &str, out: &mut String) {
        let mut first = true;
        self.walk_text(root, false, |s| {
            if !first && !sep.is_empty() {
                out.push_str(sep);
            }
            out.push_str(s);
            first = false;
        });
    }

    /// Collapsed-whitespace text (matches `" ".join(soup.get_text(" ").split())`).
    pub fn normalized_text(&self, root: NodeId) -> String {
        let mut out = String::new();
        let (mut in_ws, mut started) = (false, false);
        self.walk_text(root, false, |s| {
            push_normalized_text(s, &mut out, &mut in_ws, &mut started);
        });
        out
    }

    /// O(1)-space, zero-allocation collapsed-whitespace character count and comma count.
    pub fn normalized_text_stats(&self, root: NodeId) -> (usize, usize) {
        let (mut chars, mut commas, mut in_ws, mut started) = (0, 0, false, false);
        self.walk_text(root, false, |s| {
            count_text_stats(s, &mut chars, &mut commas, &mut in_ws, &mut started);
        });
        (chars, commas)
    }

    #[inline]
    pub fn normalized_text_len(&self, root: NodeId) -> usize {
        let (mut chars, mut in_ws, mut started) = (0, false, false);
        self.walk_text(root, false, |s| {
            count_text_len_only(s, &mut chars, &mut in_ws, &mut started);
        });
        chars
    }

    /// Collapsed-whitespace character count excluding `<script>`, `<style>`, `<noscript>`,
    /// `<template>`, and `<svg>` subtrees (for accurate text-share safeguards before cleaning).
    pub fn visible_text_len(&self, root: NodeId) -> usize {
        let (mut chars, mut in_ws, mut started) = (0, false, false);
        self.walk_text(root, true, |s| {
            count_text_len_only(s, &mut chars, &mut in_ws, &mut started);
        });
        chars
    }

    /// Single-pass, O(1)-space, zero-allocation link density computation.
    pub fn link_density(&self, root: NodeId) -> f64 {
        if self.nodes[root].detached {
            return 0.0;
        }
        let mut total_chars = 0usize;
        let mut link_chars = 0.0f64;
        let mut in_ws = false;
        let mut started = false;
        let mut weight = 0.0f64;
        let mut a_stack: SmallStack<(NodeId, f64), 8> = SmallStack::new((0, 0.0));

        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            let mut descended = false;
            if !self.nodes[id].detached {
                match self.nodes[id].kind {
                    NodeKind::Text(span) => {
                        let s = self.span_str(span);
                        if weight > 0.0 {
                            let local =
                                count_text_and_local(s, &mut total_chars, &mut in_ws, &mut started);
                            link_chars += local as f64 * weight;
                        } else {
                            count_text_len_only(s, &mut total_chars, &mut in_ws, &mut started);
                        }
                    }
                    NodeKind::Document | NodeKind::Element(_) => {
                        if let Some(ch) = self.nodes[id].first_child() {
                            if let NodeKind::Element(e) = self.nodes[id].kind
                                && e.tag == Atom::A
                            {
                                let href = self.attr_atom(id, Atom::HREF).unwrap_or("").trim();
                                let coeff = if href.is_empty() || href.starts_with('#') {
                                    0.3
                                } else {
                                    1.0
                                };
                                a_stack.push((id, weight));
                                weight = weight.max(coeff);
                            }
                            cur = Some(ch);
                            descended = true;
                        }
                    }
                    NodeKind::Comment(_) => {}
                }
            }
            if descended {
                continue;
            }
            let mut next = None;
            let mut p = id;
            while p != root {
                if let Some(sib) = self.nodes[p].next_sibling() {
                    next = Some(sib);
                    break;
                }
                match self.nodes[p].parent() {
                    Some(par) => {
                        if let Some(&(aid, prev_w)) = a_stack.last()
                            && par == aid {
                                a_stack.pop();
                                weight = prev_w;
                            }
                        p = par;
                    }
                    None => break,
                }
            }
            cur = next;
        }
        if total_chars == 0 {
            0.0
        } else {
            (link_chars / total_chars as f64).min(1.0)
        }
    }

    /// Exact single-pass O(N) link density for multiple `candidates` simultaneously,
    /// avoiding O(N * depth) re-scans of nested ancestor candidates (`<article>`/`<main>`/`<body>`).
    pub fn batch_link_density(&self, candidates: &[NodeId]) -> Vec<f64> {
        let mut out = vec![0.0f64; candidates.len()];
        if candidates.len() <= 1 {
            if let Some(&c) = candidates.first()
                && self.is_live(c) {
                    out[0] = self.link_density(c);
                }
            return out;
        }

        let mut cand_map = vec![u32::MAX; self.nodes.len()];
        for (i, &c) in candidates.iter().enumerate() {
            if c < cand_map.len() && self.is_live(c) {
                cand_map[c] = i as u32;
            }
        }

        struct CandFrame {
            node: NodeId,
            idx: usize,
            enter_total: usize,
            enter_link: f64,
            enter_started: bool,
            need_fallback: bool,
        }
        let mut cand_stack: Vec<CandFrame> = Vec::with_capacity(8);
        let mut a_stack: SmallStack<(NodeId, f64), 8> = SmallStack::new((0, 0.0));
        let mut fallback: Vec<(usize, NodeId)> = Vec::new();

        let mut total_chars = 0usize;
        let mut link_chars = 0.0f64;
        let mut in_ws = false;
        let mut started = false;
        let mut weight = 0.0f64;

        let root = self.root;
        let mut cur = self.nodes[root].first_child();
        while let Some(id) = cur {
            let mut descended = false;
            if !self.nodes[id].detached {
                match self.nodes[id].kind {
                    NodeKind::Text(span) => {
                        let s = self.span_str(span);
                        if weight > 0.0 {
                            let local =
                                count_text_and_local(s, &mut total_chars, &mut in_ws, &mut started);
                            link_chars += local as f64 * weight;
                        } else {
                            count_text_len_only(s, &mut total_chars, &mut in_ws, &mut started);
                        }
                    }
                    NodeKind::Document | NodeKind::Element(_) => {
                        if let Some(ch) = self.nodes[id].first_child() {
                            let cidx = cand_map[id];
                            if cidx != u32::MAX {
                                cand_stack.push(CandFrame {
                                    node: id,
                                    idx: cidx as usize,
                                    enter_total: total_chars,
                                    enter_link: link_chars,
                                    enter_started: started,
                                    need_fallback: weight > 0.0,
                                });
                            }
                            if let NodeKind::Element(e) = self.nodes[id].kind
                                && e.tag == Atom::A
                            {
                                let href = self.attr_atom(id, Atom::HREF).unwrap_or("").trim();
                                let coeff = if href.is_empty() || href.starts_with('#') {
                                    0.3
                                } else {
                                    1.0
                                };
                                a_stack.push((id, weight));
                                weight = weight.max(coeff);
                            }
                            cur = Some(ch);
                            descended = true;
                        }
                    }
                    NodeKind::Comment(_) => {}
                }
            }
            if descended {
                continue;
            }
            let mut next = None;
            let mut p = id;
            while p != root {
                if let Some(sib) = self.nodes[p].next_sibling() {
                    next = Some(sib);
                    break;
                }
                match self.nodes[p].parent() {
                    Some(par) => {
                        if let Some(&(aid, prev_w)) = a_stack.last()
                            && par == aid {
                                a_stack.pop();
                                weight = prev_w;
                            }
                        if let Some(cf) = cand_stack.pop_if(|top_c| par == top_c.node) {
                                if cf.need_fallback {
                                    fallback.push((cf.idx, cf.node));
                                } else {
                                    let delta = total_chars - cf.enter_total;
                                    let c_total = if cf.enter_started && delta > 0 {
                                        delta - 1
                                    } else {
                                        delta
                                    };
                                    let c_link = link_chars - cf.enter_link;
                                    out[cf.idx] = if c_total == 0 {
                                        0.0
                                    } else {
                                        (c_link / c_total as f64).min(1.0)
                                    };
                                }
                            }
                        p = par;
                    }
                    None => break,
                }
            }
            cur = next;
        }

        for (idx, node) in fallback {
            out[idx] = self.link_density(node);
        }
        out
    }

    /// Serialize `id` and its descendants as HTML iteratively (zero recursion / stack-safe).
    pub fn serialize_node(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.serialize_node_into(id, &mut out);
        out
    }

    fn serialize_node_into(&self, root: NodeId, out: &mut String) {
        enum Frame {
            Enter(NodeId),
            Close(Atom),
        }

        let mut stack: Vec<Frame> = Vec::with_capacity(32);
        stack.push(Frame::Enter(root));
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Close(tag) => {
                    out.push_str("</");
                    out.push_str(self.atom_str(tag));
                    out.push('>');
                }
                Frame::Enter(id) => {
                    if self.nodes[id].detached {
                        continue;
                    }
                    match self.nodes[id].kind {
                        NodeKind::Document => {
                            let mut ch = self.nodes[id].last_child();
                            while let Some(c) = ch {
                                stack.push(Frame::Enter(c));
                                ch = self.nodes[c].prev_sibling();
                            }
                        }
                        NodeKind::Text(span) => {
                            let s = self.span_str(span);
                            let raw_parent = self.nodes[id]
                                .parent()
                                .and_then(|p| self.tag(p))
                                .map(|t| matches!(t, "script" | "style"))
                                .unwrap_or(false);
                            if raw_parent {
                                out.push_str(s);
                            } else {
                                escape_html_text(s, out);
                            }
                        }
                        NodeKind::Comment(_) => {}
                        NodeKind::Element(e) => {
                            let tag_s = self.atom_str(e.tag);
                            out.push('<');
                            out.push_str(tag_s);
                            let mut attr_idx = e.first_attr;
                            while attr_idx != NO_ATTR {
                                let entry = self.attrs[attr_idx as usize];
                                out.push(' ');
                                out.push_str(self.atom_str(entry.key));
                                out.push_str("=\"");
                                escape_html_attr(self.span_str(entry.val), out);
                                out.push('"');
                                attr_idx = entry.next;
                            }
                            out.push('>');
                            if !is_void_element(tag_s) {
                                stack.push(Frame::Close(e.tag));
                                let mut ch = self.nodes[id].last_child();
                                while let Some(c) = ch {
                                    stack.push(Frame::Enter(c));
                                    ch = self.nodes[c].prev_sibling();
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[inline]
fn has_non_ws(s: &str) -> bool {
    if s.is_ascii() {
        s.bytes().any(|b| !b.is_ascii_whitespace())
    } else {
        s.chars().any(|c| !c.is_whitespace())
    }
}

#[inline]
fn push_normalized_text(s: &str, out: &mut String, in_ws: &mut bool, started: &mut bool) {
    if *started {
        *in_ws = true;
    }
    if s.is_ascii() {
        let bytes = s.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_whitespace() {
                if *started {
                    *in_ws = true;
                }
                i += 1;
            } else {
                if *in_ws {
                    out.push(' ');
                    *in_ws = false;
                }
                let start = i;
                i += 1;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                out.push_str(&s[start..i]);
                *started = true;
            }
        }
    } else {
        for ch in s.chars() {
            if ch.is_whitespace() {
                if *started {
                    *in_ws = true;
                }
            } else {
                if *in_ws {
                    out.push(' ');
                    *in_ws = false;
                }
                out.push(ch);
                *started = true;
            }
        }
    }
}

const ASCII_WS_LUT: [u8; 256] = {
    let mut lut = [0u8; 256];
    lut[b' ' as usize] = 1;
    lut[b'\t' as usize] = 1;
    lut[b'\n' as usize] = 1;
    lut[b'\r' as usize] = 1;
    lut[0x0C] = 1;
    lut
};

#[inline]
pub(crate) fn count_text_len_only(
    s: &str,
    chars: &mut usize,
    in_ws: &mut bool,
    started: &mut bool,
) {
    let mut dummy_commas = 0;
    count_text_core::<false, false>(s, chars, &mut dummy_commas, in_ws, started);
}

#[inline]
pub(crate) fn count_text_stats(
    s: &str,
    chars: &mut usize,
    commas: &mut usize,
    in_ws: &mut bool,
    started: &mut bool,
) {
    count_text_core::<false, true>(s, chars, commas, in_ws, started);
}

#[inline]
pub(crate) fn count_text_and_local(
    s: &str,
    total_chars: &mut usize,
    in_ws: &mut bool,
    started: &mut bool,
) -> usize {
    let mut dummy_commas = 0;
    count_text_core::<true, false>(s, total_chars, &mut dummy_commas, in_ws, started)
}

#[inline]
pub(crate) fn count_text_stats_and_local(
    s: &str,
    total_chars: &mut usize,
    commas: &mut usize,
    in_ws: &mut bool,
    started: &mut bool,
) -> usize {
    count_text_core::<true, true>(s, total_chars, commas, in_ws, started)
}

#[inline]
fn count_text_core<const COUNT_LOCAL: bool, const COUNT_COMMAS: bool>(
    s: &str,
    total_chars: &mut usize,
    commas: &mut usize,
    in_ws: &mut bool,
    started: &mut bool,
) -> usize {
    if *started {
        *in_ws = true;
    }
    let bytes = s.as_bytes();
    let mut tc = *total_chars;
    let mut cm = *commas;
    let mut ws = *in_ws;
    let mut st = *started;
    let mut lc = 0usize;
    let mut lws = false;
    let mut lst = false;

    if s.is_ascii() {
        let mut i = 0;
        let len = bytes.len();
        while i < len {
            let b = bytes[i];
            if b > b' ' {
                if ws {
                    tc += 1;
                    ws = false;
                }
                st = true;
                if COUNT_LOCAL {
                    if lws {
                        lc += 1;
                        lws = false;
                    }
                    lst = true;
                }
                let start = i;
                i += 1;
                if COUNT_COMMAS {
                    if b == b',' {
                        cm += 1;
                    }
                    while i < len && bytes[i] > b' ' {
                        cm += (bytes[i] == b',') as usize;
                        i += 1;
                    }
                } else {
                    while i < len && bytes[i] > b' ' {
                        i += 1;
                    }
                }
                let run = i - start;
                tc += run;
                if COUNT_LOCAL {
                    lc += run;
                }
            } else if ASCII_WS_LUT[b as usize] != 0 {
                if st {
                    ws = true;
                }
                if COUNT_LOCAL && lst {
                    lws = true;
                }
                i += 1;
            } else {
                if ws {
                    tc += 1;
                    ws = false;
                }
                tc += 1;
                st = true;
                if COUNT_LOCAL {
                    if lws {
                        lc += 1;
                        lws = false;
                    }
                    lc += 1;
                    lst = true;
                }
                i += 1;
            }
        }
        *total_chars = tc;
        if COUNT_COMMAS {
            *commas = cm;
        }
        *in_ws = ws;
        *started = st;
        return lc;
    }

    for ch in s.chars() {
        if ch.is_whitespace() {
            if st {
                ws = true;
            }
            if COUNT_LOCAL && lst {
                lws = true;
            }
        } else {
            if ws {
                tc += 1;
                ws = false;
            }
            tc += 1;
            if COUNT_COMMAS && matches!(ch, ',' | '\u{FF0C}' | '\u{3001}') {
                cm += 1;
            }
            st = true;
            if COUNT_LOCAL {
                if lws {
                    lc += 1;
                    lws = false;
                }
                lc += 1;
                lst = true;
            }
        }
    }
    *total_chars = tc;
    if COUNT_COMMAS {
        *commas = cm;
    }
    *in_ws = ws;
    *started = st;
    lc
}

#[inline]
pub fn is_void_element(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Zero-allocation ASCII case-insensitive substring check (`needle_lower` must be lowercase ASCII).
#[inline]
pub fn ascii_contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    if nb.is_empty() {
        return true;
    }
    if hb.len() < nb.len() {
        return false;
    }
    let first = nb[0];
    let limit = hb.len() - nb.len();
    let mut i = 0;
    while i <= limit {
        if hb[i].to_ascii_lowercase() == first {
            let mut matched = true;
            let mut j = 1;
            while j < nb.len() {
                if hb[i + j].to_ascii_lowercase() != nb[j] {
                    matched = false;
                    break;
                }
                j += 1;
            }
            if matched {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Zero-allocation CSS inline style check ignoring ASCII whitespace and case
/// (e.g., `style_has_decl(style, "display:none")`).
pub fn style_has_decl(style: &str, needle_compact_lower: &str) -> bool {
    let nb = needle_compact_lower.as_bytes();
    if nb.is_empty() {
        return true;
    }
    let hb = style.as_bytes();
    for start in 0..hb.len() {
        if hb[start].is_ascii_whitespace() {
            continue;
        }
        let mut hi = start;
        let mut ni = 0;
        while hi < hb.len() && ni < nb.len() {
            let b = hb[hi];
            hi += 1;
            if b.is_ascii_whitespace() {
                continue;
            }
            if b.to_ascii_lowercase() != nb[ni] {
                break;
            }
            ni += 1;
        }
        if ni == nb.len() {
            return true;
        }
    }
    false
}

#[inline]
fn is_css_zero_number(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut saw_digit = false;
    let mut saw_dot = false;
    for &ch in b {
        match ch {
            b'0' => saw_digit = true,
            b'.' if !saw_dot => saw_dot = true,
            _ => return false,
        }
    }
    saw_digit
}

#[inline]
fn is_css_zero_length(s: &str) -> bool {
    let s = s.trim();
    if is_css_zero_number(s) {
        return true;
    }
    for unit in ["rem", "px", "pt", "em", "%"] {
        if s.len() > unit.len() && s[s.len() - unit.len()..].eq_ignore_ascii_case(unit) {
            return is_css_zero_number(s[..s.len() - unit.len()].trim_end());
        }
    }
    false
}

/// Zero-allocation inline CSS check for visually hidden / prompt-injection-smuggling styles:
/// `display:none`, `visibility:hidden`, `opacity:0`, `font-size:0`, `color:transparent`,
/// and large negative `text-indent` (`-100` or more).
pub fn style_hides_element(style: &str) -> bool {
    for decl in style.split(';') {
        let Some((prop, raw_val)) = decl.split_once(':') else {
            continue;
        };
        let prop = prop.trim();
        let mut val = raw_val.trim();
        if val.len() >= 10 && val[val.len() - 10..].eq_ignore_ascii_case("!important") {
            val = val[..val.len() - 10].trim_end();
        }
        if prop.eq_ignore_ascii_case("display") {
            if val.eq_ignore_ascii_case("none") {
                return true;
            }
        } else if prop.eq_ignore_ascii_case("visibility") {
            if val.eq_ignore_ascii_case("hidden") {
                return true;
            }
        } else if prop.eq_ignore_ascii_case("color") {
            if val.eq_ignore_ascii_case("transparent") {
                return true;
            }
        } else if prop.eq_ignore_ascii_case("opacity") {
            if is_css_zero_number(val) {
                return true;
            }
        } else if prop.eq_ignore_ascii_case("font-size") {
            if is_css_zero_length(val) {
                return true;
            }
        } else if prop.eq_ignore_ascii_case("text-indent")
            && let Some(rest) = val.strip_prefix('-')
        {
            let digits = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits >= 3 {
                return true;
            }
        }
    }
    false
}

pub fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    let mut started = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if started {
                in_ws = true;
            }
        } else {
            if in_ws {
                out.push(' ');
                in_ws = false;
            }
            out.push(ch);
            started = true;
        }
    }
    out
}

pub fn escape_html_text(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let repl = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        if i > start {
            out.push_str(&s[start..i]);
        }
        out.push_str(repl);
        start = i + 1;
    }
    if start < s.len() {
        out.push_str(&s[start..]);
    }
}

pub fn escape_html_attr(s: &str, out: &mut String) {
    let bytes = s.as_bytes();
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let repl = match b {
            b'&' => "&amp;",
            b'"' => "&quot;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        if i > start {
            out.push_str(&s[start..i]);
        }
        out.push_str(repl);
        start = i + 1;
    }
    if start < s.len() {
        out.push_str(&s[start..]);
    }
}
