"""Build the offline manual and its full-text search index. No network access."""
from pathlib import Path
from html import escape, unescape
import json
import re

from markdown_it import MarkdownIt

BASE = Path(__file__).resolve().parent
OUT = BASE.parent / "docs"
GH = "https://github.com/OlegJakushkin/Molaris"
VERSION = "0.3.0"
MD = MarkdownIt("commonmark", {"html": True}).enable("table")
icons = {
    "book": "M12 6c-3-2-6-2-10-2v15c4 0 7 0 10 2 3-2 6-2 10-2V4c-4 0-7 0-10 2v15",
    "code": "M8 7l-5 5 5 5m8 0 5-5-5-5m-2-3-4 16",
    "arrow": "m5 12 14 0m-6-6 6 6-6 6",
    "back": "M19 12H5m6 6-6-6 6-6",
    "search": "M18 10a8 8 0 1 0-16 0 8 8 0 0 0 16 0zm-2.2 5.8L22 22",
    "menu": "M3 5h18M3 12h18M3 19h18",
    "close": "M5 5l14 14M5 19 19 5",
    "external": "M7 17 18 6M7 6h11v11",
    "sun": "M17 12a5 5 0 1 0-10 0 5 5 0 1 0 10 0M12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.5 1.5M17.5 17.5 19 19M5 19l1.5-1.5M17.5 6.5 19 5",
    "moon": "M21 14A9.4 9.4 0 0 1 10 3 9.4 9.4 0 1 0 21 14Z",
    "system": "M2 4h20v13H2ZM12 17v4m-4 0h8",
    "toc": "M8 6h13M8 12h13M8 18h13M3 6h.1M3 12h.1M3 18h.1",
    "copy": "M9 9h12v12H9zM5 15H3V3h12v2",
    "tick": "m4 12 5 5L20 6",
    "zoom": "M4 10V4h6m4 0h6v6m0 4v6h-6m-4 0H4v-6",
    "down": "m6 9 6 6 6-6",
    "download": "M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4",
    "chevron": "m9 6 6 6-6 6",
    "repo": "M4 19c0-1.5 1-3 3-3h13V3H7C5 3 4 4 4 6v13c0 1.2 1 2 3 2h13v-5M8 7h8m-8 4h5",
}

def icon(name):
    return f'<svg class="ic {name}" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="{icons[name]}"/></svg>'

def plain(body):
    return " ".join(unescape(re.sub(r"<[^>]*>", " ", body)).split())

def screenshot(key, caption):
    desc=escape(caption)
    return (f'<figure><button class="shot" type="button" aria-label="Enlarge screenshot. {desc}">'
            f'<img width="1512" height="982" src="assets/demo-{key}.webp" alt="{desc}">'
            f'<span>{icon("zoom")}</span></button><figcaption>{desc}</figcaption></figure>')

def render(page):
    slug, group, title, source = page
    headings = []
    def section(m):
        label = plain(m[1])
        ref = re.sub(r"[^a-z0-9]+", "-", label.lower()).strip("-")
        if ref in dict(headings):
            raise ValueError(f"Repeated heading {ref}")
        headings.append((ref, label))
        return f'<h2 id="{ref}">{m[1]}<a class="anchor" href="#{ref}" aria-label="Link to {label}">#</a></h2>'

    body = MD.render(source.replace("@repo", GH))
    body = re.sub(r"<h2>(.*?)</h2>", section, body)
    body = re.sub(r'<p>%%([a-z-]+) (.+?)</p>', lambda m: screenshot(m[1], unescape(m[2])), body)
    body = body.replace("<table>", '<div class="table-wrap"><table>').replace("</table>", "</table></div>")
    body = body.replace("<pre>", '<div class="code"><button aria-label="Copy code" title="Copy code">'+icon("copy")+icon("tick")+'</button><pre>').replace("</pre>","</pre></div>")
    body = body.replace('<a href="https://','<a rel="noreferrer" href="https://')
    text = re.split(r'<h2 .*?</h2>',body)
    for (ref,label),context in zip([("",title)]+headings,text):
        search.append(dict(url=slug+".html"+("#"+ref if ref else ""), title=label, page=title,
                           group=group, body=plain(context)))
    return body, headings

def shell(i, page):
    slug, group, title, source = page
    body, headings = render(page)
    blurb = plain(body.split("</p>")[0])[:180]
    nav = ""
    for category in dict.fromkeys(p[1] for p in pages):
        nav += f"<h3>{escape(category)}</h3>"
        for key,g,name,_ in pages:
            if category != g:
                continue
            active = ' aria-current="page"' if key == slug else ''
            nav += f'<a href="{key}.html"{active}>{escape(name)}</a>'
    toc = "".join(f'<a href="#{key}">{escape(label)}</a>' for key,label in headings)
    prevnext = ""
    for index,what,arrow in [(i-1,"Previous","back"), (i+1,"Next","arrow")]:
        if index < 0 or index >= len(pages):
            prevnext += "<span></span>"
        else:
            key,_,name,_ = pages[index]
            prevnext += f'<a href="{key}.html"><small>{icon(arrow)}{what}</small><strong>{escape(name)}</strong></a>'
    dev = group == "Development"
    template = (BASE/"shell.html").read_text("utf8")
    values = dict(heading=escape(title),description=escape(blurb),version=VERSION,repo=GH,
                  group=escape(group),nav=nav,toc=toc,content=body,prevnext=prevnext,code="active" if dev else "",
                  guide="" if dev else "active",slug=slug)
    template = re.sub(r"@@([a-z]+)@@",lambda m:values[m[1]],template)
    template = re.sub(r"@icon-([a-z]+)@",lambda m:icon(m[1]),template)
    (OUT/f"{slug}.html").write_text(template,encoding="utf8",newline="\n")

if __name__ == "__main__":
    pages,search=[],[]
    for source in sorted(BASE.glob("[0-9][0-9]-*.md")):
        slug=source.stem[3:]
        header,md=source.read_text("utf8").split("\n",1)
        group,title=header.split(" | ")
        pages.append((slug,group,title,md))
    assert pages[0][0]=="index"
    for i,p in enumerate(pages):
        shell(i,p)
    index = json.dumps(search,separators=(",",":"),ensure_ascii=False)
    (OUT/"assets"/"search-index.js").write_text("window.molarisPages="+index+";\n",encoding="utf8",newline="\n")
    print(f"Built {len(pages)} pages and {len(search)} search entries.")
