"""Reference implementation using Python + BeautifulSoup + markdownify + readability-cli
for offline differential benchmarking and validation of `warkdown`.
"""

import json
import re
import subprocess
from urllib.parse import urljoin, urlsplit

from bs4 import BeautifulSoup, Comment, UnicodeDammit
from markdownify import MarkdownConverter

MAX_BYTES = 256 * 1024
HEADROOM = 2048

ALWAYS_DROP = [
    "script", "style", "noscript", "template", "svg", "canvas", "iframe",
    "object", "embed", "form", "button", "input", "select", "textarea",
    "link", "meta", "dialog",
]
CHROME_TAGS = ["nav", "aside"]
SCREEN_READER_ONLY = re.compile(r"(?i)sr-only|visually-?hidden|screen-reader")
CHROME_ROLES = {
    "navigation", "banner", "contentinfo", "complementary", "search",
    "menu", "menubar", "toolbar",
}
TEXT_TYPES = {
    "application/javascript", "application/x-javascript", "application/ecmascript",
    "application/xml", "application/x-yaml", "application/yaml", "application/toml",
    "application/x-sh", "application/sql", "application/x-httpd-php",
}
PROSE_EXTENSIONS = {"", "txt", "text", "rst", "adoc", "log", "org"}
MARKDOWN_EXTENSIONS = {"md", "markdown", "mdx"}
LANGUAGES = {
    "py": "python", "rs": "rust", "js": "javascript", "mjs": "javascript",
    "ts": "typescript", "tsx": "tsx", "jsx": "jsx", "sh": "bash", "bash": "bash",
    "nix": "nix", "go": "go", "rb": "ruby", "c": "c", "h": "c", "cc": "cpp",
    "cpp": "cpp", "hpp": "cpp", "java": "java", "kt": "kotlin", "swift": "swift",
    "cs": "csharp", "php": "php", "lua": "lua", "toml": "toml", "yaml": "yaml",
    "yml": "yaml", "json": "json", "xml": "xml", "html": "html", "css": "css",
    "sql": "sql", "diff": "diff", "patch": "diff", "ex": "elixir", "exs": "elixir",
    "hs": "haskell", "ml": "ocaml", "zig": "zig", "dockerfile": "dockerfile",
    "proto": "protobuf", "csv": "csv",
}


def extension(url):
    name = urlsplit(url).path.rsplit("/", 1)[-1].lower()
    if name == "dockerfile":
        return "dockerfile"
    return name.rsplit(".", 1)[-1] if "." in name else ""


def charset_of(content_type):
    match = re.search(r"charset=[\"']?([A-Za-z0-9._-]+)", content_type or "", re.I)
    return match.group(1) if match else None


def classify(content_type, url, body):
    ct = (content_type or "").split(";")[0].strip().lower()
    ext = extension(url)
    if ct in ("text/html", "application/xhtml+xml"):
        return "html"
    if ct == "application/json" or ct.endswith("+json"):
        return "json"
    if ct in ("text/markdown", "text/x-markdown"):
        return "markdown"
    if ct.startswith("text/") or ct in TEXT_TYPES:
        return "markdown" if ext in MARKDOWN_EXTENSIONS else "text"
    if not ct or ct == "application/octet-stream":
        head = body[:1024].lstrip().lower()
        if head.startswith(b"<!doctype html") or b"<html" in head:
            return "html"
        try:
            json.loads(body.decode("utf-8"))
            return "json"
        except ValueError:
            pass
        if b"\x00" not in body[:8192]:
            try:
                body.decode("utf-8")
                return "markdown" if ext in MARKDOWN_EXTENSIONS else "text"
            except UnicodeDecodeError:
                pass
    return "binary"


def decode(body, content_type, html=False):
    hints = [c for c in [charset_of(content_type)] if c]
    text = UnicodeDammit(body, hints, is_html=html).unicode_markup
    return (text if text is not None else body.decode("utf-8", "replace")).replace("\x00", "")


def fence(text, lang=""):
    longest = max((len(m) for m in re.findall(r"`+", text)), default=0)
    ticks = "`" * max(3, longest + 1)
    return f"{ticks}{lang}\n{text.rstrip()}\n{ticks}"


def code_language(el):
    for node in (el, el.find("code"), el.parent):
        if node is None or not hasattr(node, "get"):
            continue
        for cls in node.get("class") or []:
            for prefix in ("language-", "lang-", "highlight-source-"):
                if cls.startswith(prefix):
                    return cls[len(prefix):]
    return ""


class AgentMarkdown(MarkdownConverter):
    def convert_img(self, el, text, parent_tags):
        alt = " ".join((el.get("alt") or "").split())
        src = el.get("src") or ""
        if not alt or not src.startswith(("http://", "https://")):
            return ""
        if "_inline" in parent_tags or len(src) > 200:
            return f"[image: {alt}]"
        return f"![{alt}]({src})"

    def convert_pre(self, el, text, parent_tags):
        return "\n\n" + fence(text.strip("\n"), code_language(el)) + "\n\n" if text else ""

    def convert_td(self, el, text, parent_tags):
        return super().convert_td(el, text.replace("|", "\\|"), parent_tags)

    def convert_th(self, el, text, parent_tags):
        return super().convert_th(el, text.replace("|", "\\|"), parent_tags)


def to_markdown(node):
    return AgentMarkdown(
        heading_style="atx",
        bullets="-",
        escape_underscores=False,
        escape_asterisks=False,
        escape_misc=False,
        table_infer_header=True,
        code_language_callback=code_language,
    ).convert_soup(node)


def small_image(img):
    sizes = [img.get("width"), img.get("height")]
    return any(s and str(s).isdigit() and int(s) <= 64 for s in sizes)


def clean(soup, base, chrome):
    for c in soup.find_all(string=lambda s: isinstance(s, Comment)):
        c.extract()
    for t in soup.find_all(ALWAYS_DROP):
        t.decompose()
    for t in soup.find_all(True):
        if t.decomposed or t.attrs is None:
            continue
        style = (t.get("style") or "").replace(" ", "").lower()
        if (
            t.has_attr("hidden")
            or t.get("aria-hidden") == "true"
            or "display:none" in style
            or any(SCREEN_READER_ONLY.search(c) for c in t.get("class") or [])
            or (t.name == "img" and small_image(t))
            or (chrome and t.get("role") in CHROME_ROLES)
        ):
            t.decompose()
    if chrome:
        for t in soup.find_all(CHROME_TAGS):
            t.decompose()
        for t in soup.find_all(["header", "footer"]):
            if not t.decomposed and t.find_parent(["article", "main"]) is None:
                t.decompose()
    for a in soup.find_all("a"):
        href = (a.get("href") or "").strip()
        if not href or href.startswith("#") or re.match(r"(?i)(javascript|data|vbscript):", href):
            a.attrs.pop("href", None)
        else:
            a["href"] = urljoin(base, href)
    for img in soup.find_all("img"):
        src = (img.get("src") or "").strip()
        img["src"] = urljoin(base, src) if src and not src.startswith("data:") else ""
    for table in soup.find_all("table"):
        if table.decomposed:
            continue
        own = [c for c in table.find_all(["tr", "td", "th", "tbody", "thead", "tfoot"])
               if c.find_parent("table") is table]
        if all(len(r.find_all(["td", "th"], recursive=False)) <= 1 for r in own if r.name == "tr"):
            for c in own:
                if c.name in ("td", "th"):
                    c.name = "div"
                else:
                    c.unwrap()
            table.name = "div"
    return soup


def text_length(soup):
    return len(" ".join(soup.get_text(" ").split())) if soup is not None else 0


def page_title(soup):
    for sel in (("meta", {"property": "og:title"}), ("title", {}), ("h1", {})):
        el = soup.find(*sel)
        if el is None:
            continue
        value = el.get("content") if el.name == "meta" else el.get_text(" ")
        value = " ".join((value or "").split())
        if value:
            return value[:300]
    return ""


def run_readable(html, base, readable_bin="readable", keep_classes=True, low_confidence="keep"):
    cmd = [readable_bin, "--base", base, "--json", "--quiet", "--low-confidence", low_confidence]
    if keep_classes:
        cmd.append("--keep-classes")
    cmd.append("-")
    try:
        proc = subprocess.run(cmd, input=html.encode(), capture_output=True, timeout=60)
        if proc.returncode != 0:
            return None
        return json.loads(proc.stdout)
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return None


def tidy(md):
    out, blank, in_fence = [], 0, None
    for line in md.replace("\r", "").split("\n"):
        stripped = line.strip()
        marker = re.match(r"(`{3,}|~{3,})", stripped)
        if marker and (in_fence is None or stripped.startswith(in_fence)):
            in_fence = None if in_fence else marker.group(1)
            out.append(line.rstrip())
            blank = 0
            continue
        if in_fence:
            out.append(line.rstrip())
            continue
        line = re.sub(r"\[\]\([^)]*\)", "", line).rstrip()
        if not line.strip():
            blank += 1
            if blank > 1:
                continue
            line = ""
        else:
            blank = 0
        out.append(line)
    return "\n".join(out).strip() + "\n"


def bound(text, limit):
    data = text.encode()
    if len(data) <= limit:
        return text, False
    note = f"\n\n[truncated: rendition exceeds {limit} bytes; the archive holds the full page]\n"
    budget = max(0, limit - len(note.encode()) - 16)
    cut = data[:budget].decode("utf-8", "ignore")
    newline = cut.rfind("\n")
    if newline > budget // 2:
        cut = cut[:newline]
    fences = [m.group(1) for m in re.finditer(r"(?m)^\s*(`{3,}|~{3,})", cut)]
    if len(fences) % 2:
        cut += "\n" + fences[-1]
    return cut + note, True


def front_matter(meta):
    keys = ["title", "source", "final_url", "fetched_at", "http_status",
            "content_type", "archive", "rendition", "truncated"]
    lines = ["---"]
    for key in keys:
        if key not in meta or meta[key] in (None, ""):
            continue
        lines.append(f"{key}: {json.dumps(meta[key], ensure_ascii=False)}")
    lines.append("---")
    return "\n".join(lines) + "\n\n"


def render_page(
    body_bytes,
    url,
    content_type="text/html; charset=utf-8",
    fetched_at="2026-10-29T10:00:00Z",
    archive_url="",
    max_bytes=MAX_BYTES,
    use_readability=True,
    readable_bin="readable",
):
    kind = classify(content_type, url, body_bytes)
    title = ""
    if kind == "html":
        html = decode(body_bytes, content_type, html=True)
        soup = BeautifulSoup(html, "html.parser")
        base = url
        if soup.base and soup.base.get("href"):
            base = urljoin(base, soup.base["href"])
        title = page_title(soup)
        page = clean(soup, base, chrome=True)
        main = page.find("main") or page.find(attrs={"role": "main"})
        reference = main if main is not None and text_length(main) > 0 else (page.body or page)
        reference_len = text_length(reference)
        article = run_readable(html, base, readable_bin=readable_bin) if use_readability else None
        if article and article.get("html-content"):
            node = clean(BeautifulSoup(article["html-content"], "html.parser"), base, chrome=False)
            if text_length(node) >= 0.5 * reference_len and text_length(node) > 0:
                body = to_markdown(node)
                title = article.get("title") or title
                rendition = "readability"
            else:
                body = to_markdown(reference)
                rendition = "main" if reference is main else "page"
        else:
            body = to_markdown(reference)
            rendition = "main" if reference is main else "page"
    elif kind == "json":
        text = decode(body_bytes, content_type)
        try:
            text = json.dumps(json.loads(text), indent=2, ensure_ascii=False)
        except ValueError:
            pass
        body, rendition = fence(text, "json"), "json"
    elif kind == "markdown":
        body, rendition = decode(body_bytes, content_type), "markdown"
    elif kind == "text":
        text = decode(body_bytes, content_type)
        ext = extension(url)
        if ext in PROSE_EXTENSIONS:
            body, rendition = text, "text"
        else:
            body, rendition = fence(text, LANGUAGES.get(ext, ext if ext.isalnum() else "")), "code"
    else:
        ct = (content_type or "unknown").split(";")[0].strip()
        body = (f"Binary content ({ct}, {len(body_bytes)} bytes) "
                "is not rendered as Markdown; the archive holds the file.")
        rendition = "binary"

    body = tidy(body)
    title = " ".join((title or "").split())[:300]
    if title and not re.match(r"#\s+" + re.escape(title) + r"\s*$", body.split("\n", 1)[0]):
        body = f"# {title}\n\n{body}"

    meta = {
        "title": title,
        "source": url,
        "final_url": "",
        "fetched_at": fetched_at,
        "http_status": 200,
        "content_type": (content_type or "").split(";")[0].strip(),
        "archive": archive_url,
        "rendition": rendition,
        "truncated": False,
        "source_clipped": False,
        "kind": kind,
    }
    body, cut = bound(body, max_bytes - HEADROOM)
    meta["truncated"] = cut
    markdown = front_matter(meta) + body
    meta["bytes"] = len(markdown.encode())
    return markdown, meta
