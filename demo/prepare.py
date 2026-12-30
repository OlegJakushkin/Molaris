"""Rebuild the public demonstration from exactly one verified STS-Tooth volume."""
import argparse
import gzip
import hashlib
import os
import struct
import subprocess
from pathlib import Path

import nibabel as nib
import numpy as np
from scipy import ndimage as ndi

SOURCE = "394efb55cbd12fc7f632b19ea03dfef0e86c19e65640d114e1284f5e39a5d0d9"
CROP = np.s_[:332, 72:488, :480]  # ZYX in canonical LPS
SEED = 76011


def read_public(path):
    with path.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != SOURCE:
            raise ValueError("Only STS-Tooth ROI_L_008 is accepted")
    src = nib.load(path)
    if nib.aff2axcodes(src.affine) != ("L", "A", "S"):
        raise ValueError("Unexpected orientation")
    return np.asarray(src.dataobj)[:, ::-1, :].transpose(2, 1, 0), np.array(src.header.get_zooms(), dtype=float)[::-1]


def label(scan, spacing, runtime):
    dims = (384, 460, 460)
    scale = np.array([96, 115.2, 115.2]) / np.array(dims) / spacing
    origin = (np.array(scan.shape) - 1) / 2 - (np.array(dims) - 1) / 2 * scale
    origin[0] -= 48
    sampled = ndi.affine_transform(scan, scale, origin, output_shape=dims, output="int16",
                                   order=1, mode="constant", cval=-1000)
    exe = runtime / ("molaris-infer.exe" if os.name == "nt" else "molaris-infer")
    packet = b"AVT1" + struct.pack("<III", *dims) + sampled.astype("<i2").tobytes()
    output = subprocess.run([str(exe.resolve())], input=packet, cwd=runtime, capture_output=True, check=True).stdout
    if output[:4] != b"AVM1":
        raise ValueError("Missing label header")
    ids = np.frombuffer(output[4:], np.uint8).reshape(dims)
    return ndi.affine_transform(ids, 1.0 / scale, offset=-origin / scale, output_shape=scan.shape, output="uint8", order=0)


def clean(raw):
    # Discard structures other than teeth. Smooth voxel staircases in each
    # estimated mask with a narrow Gaussian, keeping only the largest island.
    out = np.zeros(raw.shape, np.uint8)
    for idx, box in enumerate(ndi.find_objects(raw, max_label=52), 1):
        if not box:
            continue
        q = tuple(slice(max(0, b.start-5), b.stop+5) for b in box)
        v = raw[q] == idx
        v = ndi.gaussian_filter(v.astype("f4"), 1.28) >= 0.5
        parts, n = ndi.label(v)
        if n:
            counts = np.bincount(parts.ravel())[1:]
            if counts.max() > 4200:
                out[q][parts == (counts.argmax()+1)] = idx
    return out


def write_demo(scan, ids, folder):
    folder.mkdir(exist_ok=True, parents=True)
    labels = clean(ids[CROP])
    rng = np.random.default_rng(SEED)
    # Keep the dental arch and a narrow neighbourhood. Taper to a black
    # background outside this band. No original file or NIfTI metadata is copied.
    coarse = ndi.maximum_filter(labels, size=3)[::3, ::3, ::3]
    radius = ndi.distance_transform_edt(coarse == 0)
    opacity = (np.clip((10 - radius) / 4, 0, 1)).astype("f4")
    artifact = np.zeros_like(labels)
    for z in range(0, len(labels), 16):
        block = scan[CROP][z:z+16].astype("f4")
        alpha = ndi.affine_transform(opacity, [1/3]*3, [z/3, 0, 0], block.shape,
                                     mode="nearest", order=1)
        noisy = block + rng.normal(0, 14, size=block.shape)
        artifact[z:z+16] = np.clip(np.rint((noisy+1000)*alpha/16), 0, 255).astype("uint8")
    for key, value in [("voxels", artifact), ("teeth", labels)]:
        path = folder / (key + ".bin.gz")
        with path.open("xb") as f:
            with gzip.GzipFile(filename="", mode="wb", fileobj=f, mtime=0, compresslevel=6) as gz:
                gz.write(value.tobytes())
        print(key, path.stat().st_size, hashlib.sha256(path.read_bytes()).hexdigest())


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("source", type=Path)
    p.add_argument("runtime", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    image, spacing = read_public(args.source)
    write_demo(image, label(image, spacing, args.runtime), args.output)
