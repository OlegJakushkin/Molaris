Development | Optional tooth model

The optional Rust worker labels anatomical regions on the local machine. The built-in ×4 network is a separate model with a different purpose and license.

## Decide which route to use

- Try the [public demo](demo.html) to inspect an existing map.
- Open your own [two-digit FDI NIfTI mask](numbering.html#open-an-existing-map) to reuse an existing segmentation.
- To estimate a map from a new study, follow the [worker build and conversion instructions](@repo/tree/main/neural).

The [UniversalLab release](https://github.com/DCBIA-OrthoLab/SlicerAutomatedDentalTools/releases/tag/UNIVERSALLAB_MODEL) is distributed separately by its authors. Check the upstream terms and your permissions before obtaining the model. The Molaris license covers its integration code. It grants no rights to third-party checkpoints.

## Runtime layout

The portable viewer expects the following files under the directory next to its executable.

```text
Molaris.exe
Molaris/
  runtime/
    molaris-infer.exe
    universal.pt
    universal.sha256
  cache/
```

The worker also requires the matching PyTorch native libraries. Set **LIBTORCH** to the absolute torch package directory before launching the viewer. The process inherits its library search path. After installing, open a compatible scan and choose **Teeth → Run local analysis**.

## What runs locally

The app extracts a region around its dental arch estimate. The worker receives a 16-bit intensity array over local pipes. It checks the model checksum, resamples to a 0.4 mm network grid and blends eight overlapping patches. The predicted labels are returned on the input grid. The worker prefers CUDA when available.

The current crop covers about 115.2 × 115.2 × 96 mm. The main workflow accepts CT spacing of 0.12–0.65 mm but limits the requested native crop to 160 million voxels. Very fine scans can exceed that bound. The included demo uses precomputed labels.

## Limits and cache

The viewer retains eligible connected components, checks left-right consistency and runs separate experimental crown rules. The model itself supplies anatomy suggestions. It cannot assess cavities, infection, treatment need or survival.

**Run again** recomputes the suggestions. Manual segments remain separate. The cache contains sensitive derived data even without a name. Follow the [file guide](privacy.html).
