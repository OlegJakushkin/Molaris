# Molaris dental ×4

A small 3D residual convolutional network for **display experiments on a local crop**. It estimates four samples per source axis, or 64 per source voxel. The desktop viewer runs the pinned weights in Rust on the CPU. No model download or Python installation is required to view a crop.

A smaller grid step does not improve the acquisition resolution. Plausible edges, pits and fine textures can be invented or erased. Keep original voxels for measurements and segmentation. Do not use generated data to assess disease, treatment, age or prognosis.

## Release

| Item | Value |
|---|---|
| Model | [dental-x4.bin](dental-x4.bin) · 765,000 bytes · [CC BY 4.0](LICENSE-CC-BY-4.0) |
| SHA-256 | `2e6096d3ffdb184a04a5e21c5150a2503f07e52d394f2d5ec1b7a9965023951e` |
| Code | [Rust forward pass](../src/superres.rs), [training](train.py), [evaluation](evaluate.py) · MIT OR Apache-2.0 |
| Intended use | Research, visualization and code review |
| Inputs | A scalar 3D block on the source grid plus a four-cell halo. Border values repeat. The UI requests up to 64³ cells. |
| Outputs | A display-only floating-point estimate on a grid with one quarter of the source spacing in each direction. |

## How it works

Four 3 × 3 × 3 convolutions with ReLU have 48 channels each. A 1 × 1 × 1 projection returns 64 residuals. A trilinear skip path supplies the initial subvoxels. After adding the learned residuals, the algorithm shifts each block so its mean equals the input. A centre outside −1000 to 3095 repeats the original value in all 64 cells. Neighbouring estimates can still be affected by streaks, metal or extreme values.

The network takes `clamp((value − 600) / 2048, −1, 1.5)`. Its binary starts with `MSR4CNN1`, then 191,248 little-endian float32 values. Each layer stores a contiguous array in kernel Z, Y, X, input channel, output channel order and a bias vector. Phase X varies fastest, then Y, then Z. The first fine centre lies 3/8 of a source step before the first coarse centre on each axis, so corresponding cell boundaries coincide.

## Data and split

We trained this network from scratch using the [STS-Tooth dataset](https://doi.org/10.5281/zenodo.10597292) by [Wang et al., Scientific Data 12, 117 (2025)](https://doi.org/10.1038/s41597-024-04306-9), under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). We used the [MedOtter mirror at a fixed revision](https://huggingface.co/datasets/MedOtter/STS-3D-Tooth/tree/2d1fdf36e225261de5d60830579c0ca16fd499f5/ROI/Labeled). The [manifest](manifest.json) contains 44 hashes for 22 volume and mask pairs. No private examples were used. No patient images, public training scans or anatomy labels ship in this directory.

[Patch sampling](patches.py) draws 80 cubes of 64³ per volume. Three quarters preferentially sample bright voxels in the tooth mask. The rest sample bright structures. Masks guide sampling only. A 4³ block average simulates the lower-resolution input. Augmentation varies axes, intensity and noise. Training used AdamW for 12,000 steps with a batch of 12 and seed 17123. The selected checkpoint had the lowest validation MAE at step 11,000. A gradient loss across block boundaries discourages seam artifacts. The input degradation and architecture were selected using the validation files.

| File IDs | Patches | Use |
|---|---:|---|
| 001–016 | 1,280 | Training |
| 017–018 | 160 | Checkpoint selection |
| 019–022 | 320 | Held-out simulation |

The split is by volume ID. Patches can overlap within a volume. Patient independence is unverified. Four held-out volumes cannot establish performance across scanners, ages, anatomy or conditions.

## What the test measures

[Evaluation of the released weights](benchmark.json) uses the central 32³ target cells of each patch. Coarse input is rounded to scanner units. The second run adds independent Gaussian noise with a standard deviation of 40 coarse intensity units before rounding. Both baselines use the same centre convention. The stronger baseline also preserves each source average. Error is in stored intensity units. PSNR uses a reference range of 4095 and is averaged over patches.

| Simulation | Method | MAE ↓ | RMSE ↓ | PSNR ↑ |
|---|---|---:|---:|---:|
| Averaging | Trilinear | 118.93 | 174.51 | 28.42 dB |
| Averaging | Trilinear with mean correction | 93.70 | 144.45 | 30.07 dB |
| Averaging | Molaris ×4 | 71.98 | 108.69 | 32.32 dB |
| Added noise | Trilinear | 120.72 | 175.78 | 28.32 dB |
| Added noise | Trilinear with mean correction | 101.36 | 150.25 | 29.56 dB |
| Added noise | Molaris ×4 | 83.88 | 119.64 | 31.24 dB |

The largest absolute discrepancy in the model's block means was below 0.0005 in the simulation. [Training logs](metrics.json) score normalized unrounded inputs and use slightly different arithmetic. The bundled [64-value fixture](test-output.bin) independently checks the Rust implementation against the exported PyTorch model on synthetic input.

### Additional check for overlapping files

The unlabelled and labelled directories include near-duplicates with different axis directions. The [replication script](replicate.py) compares 32 × 32 × 25 block-mean fingerprints over all flips and in-plane axis swaps. Among the 22 labelled files used above, the largest correlation between two different volumes was 0.874. This screen cannot verify patient identity or rule out all overlap.

For an additional evaluation after fixing the weights, we took the first four and last four unlabelled ROI files. Four exceeded the 0.98 exclusion threshold. U001, U003, U004 and U106 closely resembled L001, L002, L003 and L021, respectively. All correlations for these pairs were above 0.999. We excluded all four, including the match to a test volume.

The remaining U002, U105, U107 and U108 provided 320 additional patches centred near bright structures without using an anatomy mask. Mean absolute errors were **69.56** for Molaris, **85.44** for corrected interpolation and **105.06** for ordinary interpolation. With added noise the errors were **81.45**, **93.41** and **107.04**. See [source hashes](extra-inputs.json) and the [replication results](replication.json). Both evaluations use the same public dataset and the same simulated degradation.

**The experiment does not test diagnostic accuracy.** Real cone-beam CT reconstruction, spatial blur, patient motion, partially filled voxels and restorative materials differ from simple averaging. Absolute grey values can vary by device. No paired native low- and high-resolution acquisitions, clinical caries labels or patient outcomes were used.

## Reproduce the experiment

Use a fresh working directory with Python 3.11 or newer. The reference run used Python 3.13, NumPy 2.4.6, NiBabel 5.5.0 and PyTorch 2.6.0 with CUDA 12.4. Install a [PyTorch wheel appropriate for your hardware](https://pytorch.org/get-started/previous-versions/). The scripts can run on the CPU. Training is slower there. Floating-point and hardware differences may affect results.

```powershell
python -m pip install numpy==2.4.6 nibabel==5.5.0
python superres/fetch.py public-sts
python superres/patches.py public-sts patches
python superres/evaluate.py patches replay.json
python superres/train.py patches experiment --steps 12000 --batch 12
cargo test --release --locked centre_matches_exported_torch_reference
```

For the supplementary evaluation, run `python superres/replicate.py public-sts extra.json --fetch`. This command downloads eight additional pinned files. Omit `--fetch` for an offline replay after downloading them.

In the main sequence only the first dataset script downloads examples. Use empty output paths. `evaluate.py` reads the committed binary. `train.py` writes a new model and fixture to the experiment folder. Keep local data outside the checkout. No training runs at application startup.
