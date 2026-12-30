# Public dental study for the demo

**Try demo** and `molaris --demo` open a real, modified [STS-Tooth](https://doi.org/10.5281/zenodo.10597292) dental CBCT example. The source is [ROI_L_008](https://huggingface.co/datasets/MedOtter/STS-3D-Tooth/blob/2d1fdf36e225261de5d60830579c0ca16fd499f5/ROI/Labeled/Image/ROI_L_008.nii.gz), credited to [Wang et al., Scientific Data 12, 117 (2025)](https://doi.org/10.1038/s41597-024-04306-9). The example and its rendered screenshots carry [CC BY 4.0](LICENSE-CC-BY-4.0).

The demo keeps a narrow region around the teeth. The scan cuts through some lower roots. Several developing or crowded teeth are visible. All tooth IDs are algorithmic suggestions. The display data exclude the original header and coordinate origin. Light noise is a visual modification. Neither adding noise nor removing names guarantees anonymity.

## What is stored

The original axes are reoriented to left, posterior and superior. The cropped array is 480 × 416 × 332 at approximately 0.156 × 0.156 × 0.150 mm. No scan is downloaded at runtime. The two compressed arrays have X varying fastest.

- `voxels.bin.gz` contains an unsigned byte per cell. The viewer decodes it as `16 × byte − 1000`. We add zero-mean Gaussian noise with standard deviation 14 before quantization. The background outside the arch fades to black.
- `teeth.bin.gz` contains the separate tooth classes. We generated these using [UniversalLab](https://github.com/DCBIA-OrthoLab/SlicerAutomatedDentalTools/releases/tag/UNIVERSALLAB_MODEL) on the source volume, then mapped them to the original grid, smoothed each class and removed small islands. These are illustrative labels. The worker and its model are separate.

This file also supplied patches to the ×4 experiment's **training** split. The demo is unsuitable as an independent test of that model. The [evaluation](../superres/README.md) uses different volumes.

## Rebuild

Use the [optional worker](../neural/README.md) and the same Python environment as the [×4 tools](../superres/README.md) with SciPy installed. Put the PyTorch library directory on the process search path. Provide the original compressed NIfTI from the pinned public mirror and an empty output directory.

```powershell
python demo/prepare.py public-sts/Image/ROI_L_008.nii.gz runtime rebuilt
```

The script accepts only the exact public input with SHA-256 `394efb55cbd12fc7f632b19ea03dfef0e86c19e65640d114e1284f5e39a5d0d9`. Changes in GPU arithmetic, model conversion or compression can change the output hashes.

| File | SHA-256 |
|---|---|
| voxels.bin.gz | `8be07a59791a8ba4da24379833352e731ff3dd5d7f64dfe26b6354f629e0a635` |
| teeth.bin.gz | `ccf03ec710b8c48abf8e1f27d272a2c9001b46e75a97169efd52c8965c164462` |
