"""Check the offline site without a network connection or a running web server."""
import json
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import urlsplit

DOCS = Path(__file__).resolve().parents[1] / "docs"


class Inspector(HTMLParser):
    def __init__(self, file):
        super().__init__()
        self.file = file
        self.ids = set()
        self.links = []
        self.h1 = 0
        self.h2 = []
        self.current = []
        s = file.read_text("utf8")
        for unresolved in ["@repo", "%%", "@icon-", "@@"]:
            assert unresolved not in s, (file, unresolved)
        self.feed(s)
        self.close()
        assert self.h1 == 1 and self.h2, file
        assert self.current == [file.name], (file, self.current)

    def handle_starttag(self, tag, pairs):
        a = dict(pairs)
        if "id" in a:
            assert a["id"] not in self.ids, (self.file, a["id"])
            self.ids.add(a["id"])
        if "aria-current" in a:
            self.current.append(a["href"])
        if tag == "h1":
            self.h1 += 1
        if tag == "h2" and "id" in a:
            self.h2.append(a["id"])
        if tag == "img":
            assert "alt" in a
        for key in ("href", "src"):
            if key in a:
                url = urlsplit(a[key])
                if url.scheme:
                    assert tag == "a" and url.scheme == "https", (self.file, a[key])
                else:
                    assert not url.netloc and not url.path.startswith("/")
                    self.links.append((url.path or self.file.name, url.fragment))


def main():
    pages = {p.name: Inspector(p) for p in DOCS.glob("*.html")}
    for path, page in pages.items():
        for target, fragment in page.links:
            assert (DOCS / target).is_file(), (path, target)
            if fragment:
                assert target in pages and fragment in pages[target].ids, (target, fragment)
    source = (DOCS / "assets/search-index.js").read_text("utf8").strip()
    records = json.loads(source.removeprefix("window.molarisPages=").removesuffix(";"))
    covered = {row["url"] for row in records}
    expected = set(pages)
    for path, page in pages.items():
        expected.update(path + "#" + anchor for anchor in page.h2)
    assert covered == expected, covered ^ expected
    print(f"{len(pages)} chapters, {len(covered)} search items and {sum(len(p.links) for p in pages.values())} local links checked")


if __name__ == "__main__":
    main()
