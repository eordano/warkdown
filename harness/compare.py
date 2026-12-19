#!/usr/bin/env python3
"""Differential correctness & similarity harness:
Compares `warkdown` (native CLI + wasm32) against the reference stack
(Python + BeautifulSoup + markdownify + readability-cli).
"""

import argparse
import base64
import difflib
import json
import os
import re
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import reference  # noqa: E402

FIXED_FETCHED_AT = "2026-10-29T10:00:00Z"
FIXED_ARCHIVE_URL = "https://fetch.example/artifacts/results/1/"

LINK_RE = re.compile(r"(?<!!)\[(?:[^\[\]]|\[[^\]]*\])*\]\((https?://[^)\s]+)\)")
IMG_RE = re.compile(r"!\[([^\]]*)\]\((https?://[^)\s]+)\)")
WORD_RE = re.compile(r"[a-z0-9_]+")
FENCE_RE = re.compile(r"(?m)^(`{3,})([a-zA-Z0-9_-]*)$")

def strip_front_matter(md):
    if md.startswith("---\n"):
        _, sep, body = md[4:].partition("\n---\n\n")
        if sep:
            return body
    return md

def tokenize_words(text):
    return WORD_RE.findall(text.lower())

def word_f1(ref_text, cand_text):
    ref_counts = Counter(tokenize_words(ref_text))
    cand_counts = Counter(tokenize_words(cand_text))
    ref_total = sum(ref_counts.values())
    cand_total = sum(cand_counts.values())
    if ref_total == 0 and cand_total == 0:
        return 1.0, 1.0, 1.0
    if ref_total == 0 or cand_total == 0:
        return 0.0, 0.0, 0.0
    overlap = sum((ref_counts & cand_counts).values())
    prec = overlap / cand_total
    rec = overlap / ref_total
    f1 = (2 * prec * rec / (prec + rec)) if (prec + rec) else 0.0
    return f1, prec, rec

def seq_similarity(a, b):
    na = " ".join(a.split())
    nb = " ".join(b.split())
    if not na and not nb:
        return 1.0
    return difflib.SequenceMatcher(None, na, nb).ratio()

def link_f1(ref_md, cand_md):
    # Strip inline image markdown before extracting outer link targets so
    # `[![alt](img_url)](link_url)` counts `link_url` cleanly.
    clean_ref = IMG_RE.sub(r"[image: \1]", ref_md)
    clean_cand = IMG_RE.sub(r"[image: \1]", cand_md)
    ref_links = set(LINK_RE.findall(clean_ref))
    cand_links = set(LINK_RE.findall(clean_cand))
    if not ref_links and not cand_links:
        return 1.0
    if not ref_links or not cand_links:
        return 0.0
    inter = len(ref_links & cand_links)
    return 2 * inter / (len(ref_links) + len(cand_links))

def fence_langs(md):
    langs = []
    in_fence = False
    for line in md.splitlines():
        m = FENCE_RE.match(line.strip())
        if m:
            if not in_fence:
                langs.append(m.group(2))
                in_fence = True
            else:
                in_fence = False
    return langs

def run_native_page(warkdown_bin, body_bytes, url, content_type, use_readability=True):
    cmd = [
        warkdown_bin, "md",
        "--front-matter", "--json",
        "--base", url,
        "--content-type", content_type,
        "--fetched-at", FIXED_FETCHED_AT,
        "--archive-url", FIXED_ARCHIVE_URL,
    ]
    if not use_readability:
        cmd.append("--no-readability")
    t0 = time.perf_counter()
    proc = subprocess.run(cmd, input=body_bytes, capture_output=True, timeout=30)
    ms = (time.perf_counter() - t0) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(f"warkdown md failed ({proc.returncode}): {proc.stderr.decode(errors='replace')}")
    data = json.loads(proc.stdout)
    return data["markdown"], data["meta"], ms

def run_native_readable(warkdown_bin, body_bytes, url, keep_classes=True):
    cmd = [
        warkdown_bin, "readable",
        "--base", url, "--json", "--quiet", "--low-confidence", "keep",
    ]
    if keep_classes:
        cmd.append("--keep-classes")
    cmd.append("-")
    t0 = time.perf_counter()
    proc = subprocess.run(cmd, input=body_bytes, capture_output=True, timeout=30)
    ms = (time.perf_counter() - t0) * 1000.0
    if proc.returncode != 0:
        return None, ms
    return json.loads(proc.stdout), ms

class WasmSession:
    def __init__(self, node_bin, wasm_path):
        runner = HERE / "wasm_runner.mjs"
        self.proc = subprocess.Popen(
            [node_bin, str(runner), str(wasm_path)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )

    def call(self, payload):
        self.proc.stdin.write(json.dumps(payload) + "\n")
        self.proc.stdin.flush()
        line = self.proc.stdout.readline()
        if not line:
            err = self.proc.stderr.read()
            raise RuntimeError(f"wasm_runner exited unexpectedly: {err}")
        resp = json.loads(line)
        return resp["result"], resp["ms"]

    def close(self):
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        self.proc.wait(timeout=5)

def evaluate_fixture(item, body_bytes, warkdown_bin, readable_bin, wasm_session, all_readability=False):
    name = item["file"]
    url = item["url"]
    ct = item.get("content_type", "text/html; charset=utf-8")
    check_rd = item.get("check_readability", False) or all_readability

    t0 = time.perf_counter()
    ref_md, ref_meta = reference.render_page(
        body_bytes, url, content_type=ct,
        fetched_at=FIXED_FETCHED_AT, archive_url=FIXED_ARCHIVE_URL,
        use_readability=True, readable_bin=readable_bin,
    )
    ref_ms = (time.perf_counter() - t0) * 1000.0

    wk_md, wk_meta, wk_ms = run_native_page(warkdown_bin, body_bytes, url, ct, use_readability=True)

    wasm_exact = None
    wasm_ms = None
    if wasm_session is not None:
        wasm_res, wasm_ms = wasm_session.call({
            "op": "render_page",
            "body_b64": base64.b64encode(body_bytes).decode("ascii"),
            "url": url,
            "content_type": ct,
            "fetched_at": FIXED_FETCHED_AT,
            "archive_url": FIXED_ARCHIVE_URL,
            "readability": True,
        })
        wasm_exact = (wasm_res["markdown"] == wk_md)

    ref_body = strip_front_matter(ref_md)
    wk_body = strip_front_matter(wk_md)
    md_f1, md_prec, md_rec = word_f1(ref_body, wk_body)
    md_seq = seq_similarity(ref_body, wk_body)
    lk_f1 = link_f1(ref_body, wk_body)
    ref_langs = fence_langs(ref_body)
    wk_langs = fence_langs(wk_body)

    leaked = [s for s in item.get("forbidden", []) if s in wk_md]
    missing = [s for s in item.get("required", []) if s not in wk_md]

    failures = []
    min_md_f1 = item.get("min_md_f1", 0.80)
    min_md_seq = item.get("min_md_seq", 0.75)
    if md_f1 < min_md_f1:
        failures.append(f"md_f1 {md_f1:.3f} < {min_md_f1:.2f}")
    if md_seq < min_md_seq:
        failures.append(f"md_seq {md_seq:.3f} < {min_md_seq:.2f}")
    if leaked:
        failures.append(f"leaked forbidden: {leaked}")
    if missing:
        failures.append(f"missing required: {missing}")
    if wasm_exact is False:
        failures.append("native != wasm output")

    rd_report = None
    if check_rd:
        html_str = reference.decode(body_bytes, ct, html=True)
        t_rd = time.perf_counter()
        ref_art = reference.run_readable(
            html_str, url, readable_bin=readable_bin, keep_classes=True, low_confidence="force"
        )
        ref_rd_ms = (time.perf_counter() - t_rd) * 1000.0

        wk_art, wk_rd_ms = run_native_readable(warkdown_bin, body_bytes, url, keep_classes=True)

        rd_wasm_exact = None
        if wasm_session is not None:
            w_art, _ = wasm_session.call({
                "op": "readability",
                "body_b64": base64.b64encode(body_bytes).decode("ascii"),
                "url": url,
                "keep_classes": True,
            })
            rd_wasm_exact = (w_art == wk_art)
            if not rd_wasm_exact:
                failures.append("readability native != wasm")

        ref_text = (ref_art or {}).get("text-content", "")
        wk_text = (wk_art or {}).get("text-content", "")
        rd_f1, rd_prec, rd_rec = word_f1(ref_text, wk_text)
        rd_seq = seq_similarity(ref_text, wk_text)
        ref_title = ((ref_art or {}).get("title") or "").strip()
        wk_title = ((wk_art or {}).get("title") or "").strip()
        min_rd_f1 = item.get("min_readability_f1", 0.80)
        if rd_f1 < min_rd_f1:
            failures.append(f"readability_f1 {rd_f1:.3f} < {min_rd_f1:.2f}")

        rd_report = {
            "ref_title": ref_title,
            "wk_title": wk_title,
            "title_match": ref_title.lower() == wk_title.lower(),
            "f1": rd_f1,
            "precision": rd_prec,
            "recall": rd_rec,
            "seq": rd_seq,
            "ref_ms": ref_rd_ms,
            "wk_ms": wk_rd_ms,
            "wasm_exact": rd_wasm_exact,
        }

    return {
        "file": name,
        "url": url,
        "ref_rendition": ref_meta["rendition"],
        "wk_rendition": wk_meta["rendition"],
        "ref_title": ref_meta["title"],
        "wk_title": wk_meta["title"],
        "md_f1": md_f1,
        "md_prec": md_prec,
        "md_rec": md_rec,
        "md_seq": md_seq,
        "link_f1": lk_f1,
        "ref_langs": ref_langs,
        "wk_langs": wk_langs,
        "leaked": leaked,
        "wasm_exact": wasm_exact,
        "ref_ms": ref_ms,
        "wk_ms": wk_ms,
        "wasm_ms": wasm_ms,
        "readability": rd_report,
        "failures": failures,
        "ref_md": ref_md,
        "wk_md": wk_md,
    }

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--warkdown", default=os.environ.get("WARKDOWN_BIN", "warkdown"))
    parser.add_argument("--wasm", default=os.environ.get("WARKDOWN_WASM", ""))
    parser.add_argument("--readable", default=os.environ.get("READABLE_BIN", "readable"))
    parser.add_argument("--node", default=os.environ.get("NODE_BIN", "node"))
    parser.add_argument("--corpus", default=str(HERE / "corpus"))
    parser.add_argument("--html", action="append", default=[], help="Ad-hoc HTML file(s) to compare")
    parser.add_argument("--base", default="https://example.com/", help="Base URL for --html files")
    parser.add_argument("--url", action="append", default=[], help="Ad-hoc live URL(s) to fetch with curl and compare")
    parser.add_argument("--no-wasm", action="store_true", help="Skip WASM comparison")
    parser.add_argument("--all-readability", action="store_true", help="Run standalone readability comparison on every fixture")
    parser.add_argument("--diff", default=None, help="Print unified diff for fixtures whose name contains this substring")
    parser.add_argument("--show-diffs", action="store_true", help="Print unified diffs for all failing fixtures")
    parser.add_argument("--json", action="store_true", help="Emit full JSON report instead of table")
    args = parser.parse_args()

    items = []
    if args.html or args.url:
        for path_str in args.html:
            p = Path(path_str)
            items.append(({"file": p.name, "url": args.base, "check_readability": True}, p.read_bytes()))
        for u in args.url:
            proc = subprocess.run(["curl", "-sSL", "--max-time", "30", u], capture_output=True, check=True)
            items.append(({"file": u, "url": u, "check_readability": True}, proc.stdout))
    else:
        corpus_dir = Path(args.corpus)
        manifest = json.loads((corpus_dir / "manifest.json").read_text())
        for entry in manifest:
            items.append((entry, (corpus_dir / entry["file"]).read_bytes()))

    wasm_session = None
    if not args.no_wasm:
        wasm_path = args.wasm or str(HERE.parent / "target/wasm32-unknown-unknown/release/warkdown.wasm")
        if Path(wasm_path).is_file():
            wasm_session = WasmSession(args.node, wasm_path)
        else:
            print(f"warning: wasm binary not found at {wasm_path}; skipping WASM checks", file=sys.stderr)

    results = []
    try:
        for entry, body_bytes in items:
            results.append(
                evaluate_fixture(
                    entry, body_bytes, args.warkdown, args.readable, wasm_session,
                    all_readability=args.all_readability,
                )
            )
    finally:
        if wasm_session is not None:
            wasm_session.close()

    total_fail = sum(1 for r in results if r["failures"])

    if args.json:
        slim = [{k: v for k, v in r.items() if k not in ("ref_md", "wk_md")} for r in results]
        print(json.dumps({"results": slim, "passed": total_fail == 0}, indent=2))
        return 1 if total_fail else 0

    print("\n=== Page-Markdown Differential Validation (bs4+markdownify+readability-cli vs warkdown) ===")
    hdr = f"{'Fixture':<28} {'Ref->Wk Mode':<23} {'WordF1':>6} {'SeqSim':>6} {'Links':>6} {'WASM':>5} {'Ref ms':>7} {'Wk ms':>6} {'WASMms':>6} {'Status'}"
    print(hdr)
    print("-" * len(hdr))
    for r in results:
        mode = f"{r['ref_rendition']}->{r['wk_rendition']}"
        wasm_flag = "-" if r["wasm_exact"] is None else ("EQ" if r["wasm_exact"] else "DIFF")
        wasm_ms_s = "-" if r["wasm_ms"] is None else f"{r['wasm_ms']:.1f}"
        status = "PASS" if not r["failures"] else "FAIL: " + "; ".join(r["failures"])
        print(
            f"{r['file']:<28} {mode:<23} {r['md_f1']:>6.3f} {r['md_seq']:>6.3f} {r['link_f1']:>6.3f} "
            f"{wasm_flag:>5} {r['ref_ms']:>7.1f} {r['wk_ms']:>6.1f} {wasm_ms_s:>6} {status}"
        )

    rd_rows = [r for r in results if r["readability"] is not None]
    if rd_rows:
        print("\n=== Standalone Readability Validation (readability-cli vs warkdown readable) ===")
        rhdr = f"{'Fixture':<28} {'Title':<6} {'WordF1':>6} {'Prec':>6} {'Rec':>6} {'SeqSim':>6} {'Ref ms':>7} {'Wk ms':>6} {'Speedup':>8}"
        print(rhdr)
        print("-" * len(rhdr))
        for r in rd_rows:
            rd = r["readability"]
            t_ok = "OK" if rd["title_match"] else "DIFF"
            spd = rd["ref_ms"] / max(rd["wk_ms"], 0.01)
            print(
                f"{r['file']:<28} {t_ok:<6} {rd['f1']:>6.3f} {rd['precision']:>6.3f} {rd['recall']:>6.3f} "
                f"{rd['seq']:>6.3f} {rd['ref_ms']:>7.1f} {rd['wk_ms']:>6.1f} {spd:>7.1f}x"
            )

    avg_f1 = sum(r["md_f1"] for r in results) / max(len(results), 1)
    avg_seq = sum(r["md_seq"] for r in results) / max(len(results), 1)
    tot_ref_ms = sum(r["ref_ms"] for r in results)
    tot_wk_ms = sum(r["wk_ms"] for r in results)
    tot_wasm_ms = sum(r["wasm_ms"] for r in results if r["wasm_ms"] is not None)
    print(
        f"\nSummary: {len(results) - total_fail}/{len(results)} passed | "
        f"avg WordF1={avg_f1:.3f}, avg SeqSim={avg_seq:.3f} | "
        f"total time: ref={tot_ref_ms:.0f}ms, native={tot_wk_ms:.0f}ms ({tot_ref_ms / max(tot_wk_ms, 0.1):.1f}x faster)"
        + (f", wasm={tot_wasm_ms:.1f}ms ({tot_ref_ms / max(tot_wasm_ms, 0.1):.0f}x faster)" if wasm_session else "")
    )

    for r in results:
        want = (args.diff is not None and args.diff in r["file"]) or (args.show_diffs and r["failures"])
        if want:
            print(f"\n--- DIFF {r['file']} (ref vs warkdown) ---")
            diff = difflib.unified_diff(
                r["ref_md"].splitlines(keepends=True),
                r["wk_md"].splitlines(keepends=True),
                fromfile=f"ref/{r['file']}.md",
                tofile=f"warkdown/{r['file']}.md",
            )
            sys.stdout.writelines(diff)

    return 1 if total_fail else 0

if __name__ == "__main__":
    sys.exit(main())
