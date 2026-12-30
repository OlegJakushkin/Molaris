"""Create a Windows license appendix from the locked Cargo graph and local sources."""
import argparse
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def notice_files(directory):
    ends = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")
    return sorted([f for f in directory.iterdir() if f.is_file() and f.name.upper().startswith(ends)])


def main():
    p = argparse.ArgumentParser()
    p.add_argument("output", type=Path)
    out = p.parse_args().output
    graph = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--offline", "--filter-platform", "x86_64-pc-windows-msvc",
         "--format-version", "1"], cwd=ROOT))
    packages = sorted(graph["packages"], key=lambda p: (p["name"], p["version"]))
    texts = {}
    index = ["Molaris · Windows third-party notices",
             "This index includes the build and test dependencies reported by Cargo.",
             "The optional worker and third-party checkpoint are separate.",
             "Dual-license expressions offer a choice. For crates with only a license",
             "expression in their package, the Apache-2.0 text is in LICENSE-APACHE.",
             "Font license notices are provided separately in licenses/fonts.",
             "CC0-1.0 is available at https://creativecommons.org/publicdomain/zero/1.0/",""]

    def add(text):
        text = text.strip().replace("\r\n", "\n")
        if text not in texts:
            texts[text] = f"N{len(texts)+1:03d}"
        return texts[text]

    dirs = {p["name"]:Path(p["manifest_path"]).parent for p in packages}
    for package in packages:
        name, version, spec = (package[k] for k in ("name", "version", "license"))
        directory = Path(package["manifest_path"]).parent
        if name=="molaris":
            continue
        files = notice_files(directory)
        refs = []
        for f in files:
            refs.append(add(f.read_text("utf-8-sig")))
        if name == "meshopt":
            hdr = next(directory.rglob("meshoptimizer.h")).read_text("utf8")
            refs.append(add(hdr[hdr.rfind("/*"):]))
        if name == "clipboard-win" and spec=="BSL-1.0":
            refs.append(add((dirs["error-code"]/"LICENSE").read_text("utf8")))
        if not refs:
            if "Apache-2.0" in spec:
                refs=["LICENSE-APACHE"]
            elif spec=="CC0-1.0":
                refs=["CC0-1.0"]
            else:
                raise ValueError("Check terms for "+name)
        if not spec:
            raise ValueError("Missing license for "+name)
        index.append(f"{name} {version}    {spec}    {', '.join(refs)}")
    for body, ref in texts.items():
        index.extend(["", "="*72, ref, "="*72, "", body])
    out.write_text("\n".join(index)+"\n", encoding="utf8")
    print(len(packages)-1,"packages,",len(texts),"unique notices")


if __name__ == "__main__":
    main()
