"""One-time development conversion. Runtime inference runs in Rust with libtorch.

Input files must be the unmodified public UNIVERSALLAB_MODEL release.
No scan data is accepted by this tool. No network calls are made.
"""
import argparse
import hashlib
import json
from pathlib import Path
import numpy as np
import torch
from dynamic_network_architectures.architectures.unet import ResidualEncoderUNet

EXPECTED = {
    "plans.json": "46136ab5ac5a0418ba199ae19f3bc8b2316b76601715bbb9ee94c5deecaafa4c",
    "dataset.json": "8dbed7d097fc2ccca67ec1ff8a92a25b2f914a5b466c587486439990c4b4b3ac",
    "checkpoint_final.pth": "c967bb566c60470c6a85c8dc4c674aeec895f2c20dbe451ec08f8b60ddfda81d",
}

def digest(p):
    with p.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()

def load(folder):
    for file, expected in EXPECTED.items():
        if digest(folder / file) != expected:
            raise ValueError(f"Release file failed integrity check: {file}")
    plans = json.loads((folder / "plans.json").read_text())
    config = plans["configurations"]["3d_fullres"]
    params = config["architecture"]["arch_kwargs"]
    params.update(conv_op=torch.nn.Conv3d, norm_op=torch.nn.InstanceNorm3d,
                  nonlin=torch.nn.LeakyReLU)
    model = ResidualEncoderUNet(input_channels=1, num_classes=56,
                               deep_supervision=False, **params)
    safe = [np._core.multiarray.scalar, np.dtype, type(np.dtype("float64")),
            type(np.dtype("float32")), type(np.dtype("int64"))]
    with torch.serialization.safe_globals(safe):
        checkpoint = torch.load(folder / "checkpoint_final.pth", weights_only=True,
                                map_location="cpu", mmap=True)
    model.load_state_dict(checkpoint["network_weights"], strict=True)
    return model.eval()

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    torch.set_num_threads(3)
    model = load(args.input)
    args.output.mkdir(parents=True, exist_ok=True)
    with torch.no_grad():
        inp = torch.linspace(-1,1,32*32*64).reshape(1,1,32,32,64)
        graph = torch.jit.trace(model, inp, check_trace=False)
        # Verify a different input shape to catch shape-dependent tracing mistakes.
        other = torch.linspace(1,-1,64*32*32).reshape(1,1,64,32,32)
        torch.testing.assert_close(graph(other),model(other))
        path = args.output / "universal.pt"
        graph.save(str(path))
        print("Verified scripted model", path.stat().st_size, digest(path))
        (args.output / "universal.sha256").write_text(digest(path) + "\n", encoding="ascii")

if __name__ == "__main__":
    main()
