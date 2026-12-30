"""Package a reviewed Windows release. Run after building the viewer and notices."""
import argparse
import hashlib
from pathlib import Path
import posixpath
import re
import subprocess
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]
VERSION = tomllib.loads((ROOT/"Cargo.toml").read_text("utf8"))["package"]["version"]
REPO = "https://github.com/OlegJakushkin/Molaris"
NAME = f"Molaris-v{VERSION}-windows-x64.zip"
START = f"""Molaris {VERSION} for Windows x64

Extract the entire archive into a new writable folder and start Molaris.exe.
Choose Try demo to explore the included public STS-Tooth case. Open a local
DICOM directory with Open. Use Molaris.exe --compat for compatibility mode.

Open docs/index.html for the searchable offline manual.
Read docs/regions.html for signal overlays and docs/detail.html for the
open-weight dental 4x display model. Neither can establish disease. The
original scan and a clinical examination are essential for dental decisions.

For a new study, use a matching FDI label map or set up the optional worker
as described in docs/worker.html. The separate anatomy checkpoint and
libtorch are excluded. The viewer and demo work without those components.

Software is MIT OR Apache-2.0. The demo, its screenshots and dental 4x
weights are CC BY 4.0. See NOTICE, the license files and THIRD_PARTY.txt.
Keep scans, caches, screenshots and derived files private.

Source and releases
{REPO}
"""


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("directory", type=Path, help="Output folder with THIRD_PARTY.txt")
    opts = parser.parse_args()
    dest = opts.directory.resolve()
    archive = dest/NAME
    checksum = dest/(NAME+".sha256")
    if archive.exists() or checksum.exists():
        raise FileExistsError("Choose a new release directory")
    if subprocess.check_output(["git", "status", "--porcelain", "--untracked-files=no"], cwd=ROOT):
        raise RuntimeError("Commit the reviewed source and generated manual before packaging")
    tracked = set(subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT).decode().strip("\0").split("\0"))
    # Never collect a study folder, workspace, cache, screenshot directory or build tree.
    allowed = {
        "LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "README.md",
        "demo/LICENSE-CC-BY-4.0", "demo/README.md", "neural/README.md",
        "superres/LICENSE-CC-BY-4.0", "superres/README.md",
    }
    for name in tracked:
        if re.fullmatch(r"docs/[a-z-]+\.html|docs/FEATURES\.md|docs/assets/[a-z-]+\.(css|js|webp|svg)", name):
            allowed.add(name)
        if re.fullmatch(r"licenses/fonts/[\w.-]+\.txt|vendor/(craft-mesh|egui-phosphor)/LICENSE-(MIT|APACHE)",name):
            allowed.add(name)
    if not allowed <= tracked or "docs/index.html" not in allowed:
        raise RuntimeError("Distribution files missing")
    files = {key: (ROOT/key).read_bytes() for key in allowed}
    for key in allowed:
        if not key.endswith(".md"):
            continue
        def link(match):
            target = match.group(1)
            if target.startswith(("https://","http://","#")):
                return match[0]
            path = posixpath.normpath(posixpath.join(posixpath.dirname(key),target))
            if path in allowed or any(x.startswith(path+"/") for x in allowed):
                return match[0]
            if path not in tracked:
                raise ValueError(f"Check link from {key} to {path}")
            return f"]({REPO}/blob/v{VERSION}/{path})"
        files[key] = re.sub(r"\]\(([^)]+)\)",link,files[key].decode("utf8")).encode("utf8")
    files["Molaris.exe"] = (ROOT/"target/release/molaris.exe").read_bytes()
    files["THIRD_PARTY.txt"] = (dest/"THIRD_PARTY.txt").read_bytes()
    files["START-HERE.txt"] = START.replace("\n","\r\n").encode("utf8")
    if files["Molaris.exe"][:2] != b"MZ" or not files["THIRD_PARTY.txt"].startswith(b"Molaris"):
        raise ValueError("Check executable and notices")
    with zipfile.ZipFile(archive, "x") as z:
        for name, data in sorted(files.items()):
            z.writestr(zipfile.ZipInfo(name),data,compress_type=zipfile.ZIP_DEFLATED,compresslevel=9)
    with zipfile.ZipFile(archive) as z:
        if z.testzip() is not None or any(z.read(key)!=data for key,data in files.items()):
            raise ValueError("Archive validation failed")
    sha = hashlib.sha256(archive.read_bytes()).hexdigest()
    with checksum.open("x",encoding="ascii",newline="\n") as f:
        f.write(f"{sha}  {NAME}\n")
    print(len(files),"files",archive.stat().st_size,"bytes",sha)


if __name__=="__main__":
    main()
