"""Fetch only the CC BY 4.0 STS-Tooth crops described by manifest.json.
No arguments accept user images. The path is a dedicated public training directory.
"""
import argparse
import hashlib
import json
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
from urllib.request import Request, urlopen
import time

BASE = ("https://huggingface.co/datasets/MedOtter/STS-3D-Tooth/resolve/"
        "2d1fdf36e225261de5d60830579c0ca16fd499f5/ROI/Labeled/")

def digest(path):
    with path.open("rb") as fp:
        return hashlib.file_digest(fp, "sha256").hexdigest()

def get(root, item):
    category, idx, checksum = item
    assert category in ("Image", "Mask") and 1 <= idx <= 22
    name = f"ROI_L_{idx:03d}.nii.gz"
    path = root / category / name
    if path.is_file():
        if digest(path) == checksum:
            return
        raise RuntimeError("Unexpected file already exists at " + str(path))
    path.parent.mkdir(parents=True,exist_ok=True)
    partial = path.with_suffix(".partial")
    for attempt in range(4):
        try:
            req = Request(BASE + category + "/" + name,headers={"User-Agent":"Molaris-Training/1.0"})
            with urlopen(req, timeout=90) as stream, partial.open("wb") as out:
                while block := stream.read(1024*1024):
                    out.write(block)
            if digest(partial) != checksum:
                raise ValueError("SHA-256 mismatch")
            partial.rename(path)
            print(category,name,"verified",flush=True)
            return
        except (OSError,ValueError) as error:
            if attempt == 3:
                raise RuntimeError(f"Failed to fetch {name}") from error
            print(name,"retry",str(error)[:110],flush=True)
            time.sleep(3 * (attempt + 1))

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("root",type=Path)
    args=ap.parse_args()
    items=json.loads(Path(__file__).with_name("manifest.json").read_text("utf-8"))
    with ThreadPoolExecutor(max_workers=3) as pool:
        list(pool.map(lambda item:get(args.root,item),items))
if __name__=="__main__":
    main()
