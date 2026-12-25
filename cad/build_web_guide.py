r"""The build guide as a web page: docs\index.html, served by GitHub Pages.

Run:  .venv\Scripts\python.exe cad\build_web_guide.py      (after build_guide_pdf.py)

The text, drawings and pictures come straight from build_guide_pdf.py, so the page and the PDF
always say the same. This file only adds the web layout: a side menu, a PDF download button and
tick boxes that remember what's done (in the reader's own browser). It also copies the pictures
and the PDF into docs\.
"""
import re
import shutil
from pathlib import Path

from PIL import Image

import build_guide_pdf as G

ROOT = Path(__file__).resolve().parent.parent
DOCS = ROOT / "docs"
SRC = G.HTML.parent
PDF_NAME = "Domino-Build-Guide.pdf"
REPO = "https://github.com/woodtho/domino-console"
DESC = ("Build a games console for a child: 3D-printed case, discs and animal tokens, NFC readers, LED rings and a "
        "Raspberry Pi 5. Every step, for a first-time builder.")

CSS = r"""
html { scroll-behavior: smooth; scroll-padding-top: 16px; }
:root, :root[data-theme] { --font-display: "Bahnschrift", "Segoe UI", system-ui, -apple-system, sans-serif;
  --font-body: "Segoe UI", system-ui, -apple-system, Roboto, sans-serif; --font-mono: "Cascadia Mono", ui-monospace, Menlo, Consolas, monospace; }
body { font-size: 16px; line-height: 1.6; }
.shell { display: grid; grid-template-columns: 290px minmax(0, 1fr); }
nav.side { display: block; margin: 0; position: sticky; top: 0; height: 100vh; overflow-y: auto; box-sizing: border-box; padding: 22px 14px 30px 20px;
  border-right: 1px solid var(--line); background: #FAF9F6; font-size: 14px; }
.side b.t { display: block; font: 700 19px/1.2 var(--font-display); margin-bottom: 12px; }
.side a { display: block; padding: 4px 6px 4px 32px; text-indent: -26px; border: 0; border-radius: 4px; line-height: 1.35; }
.side a:hover { background: #EFEDE6; }
.side a.on { background: #F3E3D6; font-weight: 600; }
.side .s { margin: 16px 6px 4px; font: 600 11px var(--font-mono); letter-spacing: .1em; text-transform: uppercase; color: #985020; }
.side .n { display: inline-block; width: 26px; text-indent: 0; font: 600 12px var(--font-mono); color: #985020; }
.btns { display: flex; flex-wrap: wrap; gap: 10px; margin: 18px 0; }
a.btn { display: inline-block; padding: 11px 18px; border: 2px solid #985020; border-radius: 6px; background: #985020; color: #fff; font: 600 16px var(--font-body); }
a.btn:hover { background: #7F411A; border-color: #7F411A; } a.btn.alt { background: #fff; color: #985020; }
.side .btns { flex-direction: column; margin: 0 0 6px; } .side a.btn { font-size: 14px; padding: 8px 12px; text-align: center; text-indent: 0; border: 2px solid #985020; }
.side a.btn:hover { background: #7F411A; } .side a.btn.alt:hover { background: #F3E3D6; }
main { box-sizing: border-box; width: 100%; max-width: 980px; margin: 0 auto; padding: 36px 28px 90px; }
.cover { height: auto; display: block; } .cover h1 { font-size: clamp(34px, 6vw, 56px); } .cover .sub { font-size: 19px; }
.cv-grid { margin-top: 0; } .cv-grid span { font-size: 15px; } .eyebrow { font-size: 12px; line-height: 1.4; }
.toc { margin-top: 56px; } .toc-p, .toc-dots { display: none; } .toc-h { font-size: 30px; }
.toc-row { font-size: 16px; } .toc-n { font-size: 14px; } .toc-t i { font-size: 13px; } .toc-hint { font-size: 14px; }
.toc-sub { font-size: 14px; padding-top: 4px; padding-bottom: 4px; } .toc-sec { font-size: 12px; }
.part { margin-top: 84px; } .part-head h2 { font-size: 30px; } .pn { font-size: 20px; } .time { font-size: 14px; } .toplink { font-size: 12px; }
h3 { font-size: 20px; margin-top: 30px; } .lede { font-size: 18px; }
ol.do li { grid-template-columns: 24px 26px minmax(0, 1fr); margin-bottom: 11px; } ol.do li::before { font-size: 15px; line-height: 1.6; } ol.do li .tick { margin-top: 3px; }
.tick { position: relative; box-sizing: border-box; width: 18px; height: 18px; cursor: pointer; }
.tick::before { content: ""; position: absolute; inset: -8px; }
.tick[aria-checked="true"] { background: #2A7A45; border-color: #2A7A45; }
.tick[aria-checked="true"]::after { content: ""; position: absolute; left: 4.5px; top: 1px; width: 4px; height: 8px; border: solid #fff; border-width: 0 2px 2px 0; transform: rotate(45deg); }
li:has(> .tick[aria-checked="true"]) > div { color: var(--muted); }
.callout { padding: 12px 18px; } .callout .ct { font-size: 18px; }
dl.gloss { columns: 2; } dt { font-size: 17px; } dd { font-size: 15px; }
.tw { overflow-x: auto; margin: 12px 0 18px; } .tw table { margin: 0; }
table, table.list td { font-size: 14.5px; line-height: 1.45; } th { font-size: 12px; } td, table.list td { padding: 8px; } .opt { font-size: 11px; }
.legend, .note, figcaption { font-size: 14px; } .toc-row .toc-t i { color: var(--muted); }
.scroll { overflow-x: auto !important; } figure svg { max-height: none; } main img { height: auto; }
.step { margin-top: 40px; } .step-n { font-size: 15px; }
.progress { margin-top: 14px; padding: 0 6px; color: var(--muted); font-size: 13px; }
.progress button { font: inherit; color: #2F5E8C; background: none; border: 0; padding: 4px 0; text-decoration: underline; cursor: pointer; }
.up { display: none; }
:focus-visible { outline: 3px solid #2C68CF; outline-offset: 2px; }
@media (max-width: 1040px) {
  .shell { display: block; } nav.side { display: none; } main { padding: 22px 16px 90px; }
  .up { display: block; position: fixed; right: 14px; bottom: 14px; padding: 11px 16px; border-radius: 24px; background: #1C1D21; color: #fff; font-weight: 600; font-size: 14px; box-shadow: 0 2px 8px #0005; }
}
@media (max-width: 640px) {
  dl.gloss { columns: 1; } figure.half, figure.third { width: 100%; } .cv-grid { grid-template-columns: 1fr; }
  .part-head h2 { font-size: 25px; } .tw table { min-width: 560px !important; } a.xref { white-space: normal; }
}
@media (prefers-reduced-motion: reduce) { html { scroll-behavior: auto; } }
@media print { nav.side, .up, .btns { display: none; } .shell { display: block; } main { max-width: none; } }
"""

JS = r"""
(function () {
  var KEY = "domino-guide-ticks", done = {}, ticks = [].slice.call(document.querySelectorAll("main .tick")), seen = {};
  try { done = JSON.parse(localStorage.getItem(KEY)) || {}; } catch (e) {}
  var count = document.getElementById("count");
  function show() { count.textContent = ticks.filter(function (t) { return done[t.dataset.k]; }).length + " of " + ticks.length + " boxes ticked"; }
  function set(t, on) { t.setAttribute("aria-checked", on ? "true" : "false"); }
  ticks.forEach(function (t) {
    var row = t.closest("li, tr"), sec = t.closest("section[id]"), text = row ? row.textContent.replace(/\s+/g, " ").trim() : "";
    var k = (sec ? sec.id : "") + "|" + text.slice(0, 90); seen[k] = (seen[k] || 0) + 1;
    t.dataset.k = k + "|" + seen[k];                     // by its words, so ticks survive small edits elsewhere
    t.setAttribute("role", "checkbox"); t.tabIndex = 0; t.setAttribute("aria-label", "Done: " + text.slice(0, 120));
    set(t, done[t.dataset.k]);
    function flip() {
      if (done[t.dataset.k]) delete done[t.dataset.k]; else done[t.dataset.k] = 1;
      set(t, done[t.dataset.k]); show();
      try { localStorage.setItem(KEY, JSON.stringify(done)); } catch (e) {}
    }
    t.addEventListener("click", flip);
    t.addEventListener("keydown", function (e) { if (e.key === " " || e.key === "Enter") { e.preventDefault(); flip(); } });
  });
  show();
  document.getElementById("clear").addEventListener("click", function () {
    if (this.dataset.sure) { done = {}; ticks.forEach(function (t) { set(t, false); }); show();
      try { localStorage.removeItem(KEY); } catch (e) {} delete this.dataset.sure; this.textContent = "Clear all ticks"; }
    else { this.dataset.sure = 1; this.textContent = "Press again to clear them all"; }
  });
  // the side menu follows the Part you're reading
  var links = {}, on; document.querySelectorAll(".side a[href^='#']").forEach(function (a) { links[a.hash.slice(1)] = a; });
  var parts = Object.keys(links).map(function (k) { return document.getElementById(k); }).filter(Boolean);
  function follow() {
    var cur = parts[0]; parts.forEach(function (p) { if (p.getBoundingClientRect().top < 140) cur = p; });
    var a = links[cur.id]; if (a === on) return; if (on) on.classList.remove("on"); on = a; a.classList.add("on");
    var s = a.closest(".side"); if (s.clientHeight) s.scrollTop = a.offsetTop - s.clientHeight / 2;
  }
  addEventListener("scroll", follow, { passive: true }); follow();
})();
"""


def buttons(size):
    return (f'<div class="btns"><a class="btn" href="{PDF_NAME}" download>Download the PDF ({size:.0f} MB)</a>'
            f'<a class="btn alt" href="{REPO}">Files on GitHub</a></div>')


def side(size):
    rows = ['<a href="#contents"><span class="n"></span>Contents</a>']
    for sec, parts in G.SECTIONS:
        rows.append(f'<div class="s">{G.esc(sec)}</div>')
        rows += [f'<a href="#{k}"><span class="n">{G.NUM[k]}</span>{G.esc(t)}</a>' for k, t, _ in parts]
    return (f'<nav class="side" aria-label="Parts of the guide"><b class="t">Building the Domino</b>{buttons(size)}'
            f'<div class="progress"><span id="count"></span><br><button type="button" id="clear">Clear all ticks</button></div>'
            f'{"".join(rows)}</nav>')


def sized(m):
    """Give a picture its size, so the page doesn't jump (and links land right) as pictures load."""
    with Image.open(SRC / m.group(1)) as im:
        return f'<img width="{im.width}" height="{im.height}" src="{m.group(1)}"'


def page(size):
    body = G.linkify(G.body({}))
    note = "Each Part also has a Contents link at its top right, and the PDF has bookmarks."
    assert note in body
    body = body.replace(note, "The tick boxes work: your ticks are kept in this browser, on this device only.")
    grid = '<div class="cv-grid">'
    assert body.count(grid) == 1
    body = body.replace(grid, buttons(size) + grid)
    body = re.sub(r"(<table\b.*?</table>)", r'<div class="tw">\1</div>', body, flags=re.S)
    body = body.replace("<img ", '<img loading="lazy" ').replace('<img loading="lazy" class="cv-img"', '<img class="cv-img"')
    body, n = re.subn(r'<img(?: loading="lazy")?(?: class="cv-img")? src="([^"]+)"', lambda m: sized(m).replace("<img", m.group(0).split(" src=")[0], 1), body)
    assert n == body.count("<img "), "a picture has no size"
    # the print stylesheet, less the rules that only make sense on paper
    css = re.sub(r"@page.*?(?=:root, :root)", "", G.CSS, count=1, flags=re.S).replace(".art { min-width: 0 !important; padding: 6px; }", ".art { padding: 6px; }")
    return (f'<!doctype html>\n<html lang="en" data-theme="light"><head><meta charset="utf-8">'
            f'<meta name="viewport" content="width=device-width, initial-scale=1"><title>Building the Domino</title>'
            f'<meta name="description" content="{DESC}"><meta property="og:title" content="Building the Domino">'
            f'<meta property="og:description" content="{DESC}"><meta property="og:image" content="https://woodtho.github.io/domino-console/img/case-hero.jpg">'
            f'<style>{G.W.CSS}{css}{CSS}</style></head><body><div class="shell">{side(size)}<main>{body}</main></div>'
            f'<a class="up" href="#contents">Contents</a><script>{JS}</script></body></html>\n')


def main():
    DOCS.mkdir(exist_ok=True)
    shutil.copy2(G.PDF, DOCS / PDF_NAME)
    h = page(G.PDF.stat().st_size / 1e6)
    for d in ("img", "renders"):
        shutil.rmtree(DOCS / d, ignore_errors=True)
    refs = sorted(set(re.findall(r'(?:src|href)="((?:img|renders)/[^"]+)"', h)))
    for r in refs:
        (DOCS / r).parent.mkdir(exist_ok=True)
        shutil.copy2(SRC / r, DOCS / r)
    (DOCS / ".nojekyll").write_text("")
    (DOCS / "index.html").write_text(h, encoding="utf-8", newline="\n")
    ids = set(re.findall(r'\bid="([^"]+)"', h))
    dead = sorted({a for a in re.findall(r'href="#([^"]+)"', h) if a not in ids})
    if dead:
        raise SystemExit(f"links to nowhere: {dead}")
    print(f"docs/index.html: {len(h) // 1024} KB, {len(refs)} pictures, {h.count('class=\"tick\"')} tick boxes, no dead links")


if __name__ == "__main__":
    main()
