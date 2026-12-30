"""Assess the released binary under simulated resolution loss, using the viewer's intensity guard."""
import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
import torch

from train import Network, phases, interior, load, scaled

HERE = Path(__file__).resolve().parent
METHODS = ("trilinear", "mean_preserving_trilinear", "cnn")


@torch.no_grad()
def read_weights():
    data = (HERE / "dental-x4.bin").read_bytes()
    sha = hashlib.sha256(data).hexdigest()
    if sha != json.loads((HERE / "metrics.json").read_text("ascii"))["sha256"] or data[:8] != b"MSR4CNN1":
        raise ValueError("Unexpected model")
    model = Network()
    values = np.frombuffer(data[8:], dtype="<f4").copy()
    for layer in model.layers:
        if isinstance(layer, torch.nn.Conv3d):
            n = layer.weight.numel()
            o, i, z, y, x = layer.weight.shape
            k = values[:n].reshape(z, y, x, i, o).transpose(4, 3, 0, 1, 2)
            layer.weight.copy_(torch.from_numpy(k))
            layer.bias.copy_(torch.from_numpy(values[n:n+o]))
            values = values[n+o:]
    if len(values) != 0:
        raise ValueError("Unexpected model size")
    return model.eval(), sha


def summary(errors):
    """Each row corresponds to a single patch. All patches have equal size."""
    out = {}
    for key, e in zip(METHODS, errors):
        mae, mse = e[:, 0], e[:, 1]
        out[key] = dict(mae=float(mae.mean()), rmse=float(np.sqrt(mse.mean())),
                        mean_patch_psnr_db=float((20 * np.log10(4095 / np.sqrt(mse))).mean()),
                        max_block_mean_error=float(e[:, 2].max()))
    out["patches"] = errors.shape[1]
    out["cnn_mae_lower_than_corrected"] = int((errors[2, :, 0] < errors[1, :, 0]).sum())
    return out


@torch.no_grad()
def performance(model, images, sigma):
    torch.manual_seed(3491)
    errors = []
    for hr in torch.split(images, 8):
        target = phases(hr.float())
        raw = target.mean(1, keepdim=True)
        # A second, noisier simulation checks sensitivity to the observation model.
        noise = torch.randn(raw.shape, device="cpu").to(raw.device) * sigma
        native = (raw + noise).round()
        pred, _ = model(scaled(native))
        cnn = torch.where((native >= -1000) & (native <= 3095), pred * 2048 + 600, native)
        base = torch.nn.functional.conv3d(native, model.interp, padding=1)
        anchored = base - base.mean(1, keepdim=True) + native
        row = []
        for fine in (base, anchored, cnn):
            delta = interior(fine - target).flatten(1)
            offset = interior(fine.mean(1, keepdim=True) - native).flatten(1)
            row.append(torch.stack((delta.abs().mean(1), delta.square().mean(1), offset.abs().amax(1)), 1))
        errors.append(torch.stack(row).cpu().double().numpy())
    errors = np.concatenate(errors, axis=1)
    rows = [summary(errors[:, i:i+80, :]) for i in range(0, errors.shape[1], 80)]
    return dict(sigma=sigma, pooled=summary(errors), by_volume=rows)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("patches", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    torch.set_num_threads(3)
    torch.backends.cudnn.allow_tf32 = False
    device = "cuda" if torch.cuda.is_available() else "cpu"
    model, sha = read_weights()
    model = model.to(device)
    test = load(args.patches, range(19, 23), device)
    results = [performance(model, test, sigma) for sigma in (0, 40)]
    record = dict(sha256=sha, volume_ids=[19, 20, 21, 22], experiments=results)
    with args.output.open("x", encoding="ascii") as f:
        json.dump(record, f, indent=2)
        f.write("\n")
    print(json.dumps([r["pooled"] for r in results], indent=2))


if __name__ == "__main__":
    main()
