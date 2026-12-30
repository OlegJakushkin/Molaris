"""Deterministic 3D patches from the pinned public study. Hash every input before reading."""
import argparse
import json
from pathlib import Path
import numpy as np
import nibabel as nib
from fetch import digest

def crop(root, i, manifest):
    arrays = []
    for kind in ["Image", "Mask"]:
        path = root / kind / f"ROI_L_{i:03d}.nii.gz"
        if digest(path) != manifest[kind, i]:
            raise ValueError(f"Input failed verification at {kind} {i}")
        obj = nib.load(path)
        arrays.append(np.asanyarray(obj.dataobj))
    v, mask = arrays
    if v.shape != mask.shape or v.dtype != np.dtype("int16"):
        raise ValueError("Expected paired 3D arrays in the published format")
    # NIfTI XYZ -> ZYX, integer intensities. Avoid cropping only uniform background.
    v = v.transpose(2,1,0)
    m = mask.transpose(2,1,0)[::4,::4,::4]
    high = v[::4,::4,::4] >= 950
    tooth = np.argwhere((m>0) & high) * 4
    hard = np.argwhere(high) * 4
    rng = np.random.default_rng(3443 + i)
    blocks = []
    for k in range(80):
        candidates = tooth if k%4 and len(tooth) else hard
        p = candidates[rng.integers(len(candidates))]+rng.integers(-11,12,size=3)
        a = np.clip(p-32, 0, np.array(v.shape)-64)
        blocks.append(v[tuple(slice(z,z+64) for z in a)])
    print(f"volume {i:02d}, x-y-z spacing {np.round(obj.header.get_zooms(),4)}, 80 patches", flush=True)
    return np.stack(blocks).astype('<i2')

def main():
    ap=argparse.ArgumentParser()
    ap.add_argument("root",type=Path)
    ap.add_argument("output",type=Path)
    args=ap.parse_args()
    doc=json.loads(Path(__file__).with_name("manifest.json").read_text("ascii"))
    manifest={(k,i):v for k,i,v in doc}
    args.output.mkdir(exist_ok=True)
    for i in range(1,23):
        path=args.output/f"patch-{i:02d}.npy"
        if path.exists():
            assert np.load(path,mmap_mode="r",allow_pickle=False).shape==(80,64,64,64)
            continue
        pairs=crop(args.root,i,manifest)
        with path.open("xb") as f:
            np.save(f, pairs, allow_pickle=False)

if __name__=="__main__":
    main()
