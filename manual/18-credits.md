Development | Sources and licenses

Molaris source is available under [MIT](@repo/blob/main/LICENSE-MIT) or [Apache-2.0](@repo/blob/main/LICENSE-APACHE), at your option. Fonts, vendored code, example data and model files retain their own terms.

## Desktop foundations

[TextureCraft](https://github.com/storytold/texturecraft) provided the Rust desktop foundation, shared geometry, view mapping and theme code. [craft-libs](https://github.com/storytold/craft-libs) provided mesh readers. Molaris removes the painting, baking, material graph and launcher workflows. See the [notice](@repo/blob/main/NOTICE) for pinned source revisions and changes.

Other building blocks include [egui](https://github.com/emilk/egui), [wgpu](https://github.com/gfx-rs/wgpu), [dicom-rs](https://github.com/Enet4/dicom-rs), [nifti-rs](https://github.com/Enet4/nifti-rs), [ndarray](https://github.com/rust-ndarray/ndarray) and [meshoptimizer](https://github.com/zeux/meshoptimizer). The Windows archive includes third-party license notices.

## Data and open weights

[Wang et al., Scientific Data 12, 117 (2025)](https://doi.org/10.1038/s41597-024-04306-9) released the [STS-Tooth dataset](https://doi.org/10.5281/zenodo.10597292) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). We obtained the 3D subset from the [MedOtter mirror](https://huggingface.co/datasets/MedOtter/STS-3D-Tooth).

The demo and screenshots use a cropped, lightly noised and quantized derivative of ROI_L_008 with estimated labels. The [demonstration](@repo/tree/main/demo) and [dental 4× weights](@repo/tree/main/superres) carry CC BY 4.0. The ×4 network was trained from scratch on public dental patches. The original volumes are not distributed with the project.

The [optional anatomy model](https://github.com/DCBIA-OrthoLab/SlicerAutomatedDentalTools/releases/tag/UNIVERSALLAB_MODEL) is external. The model weights, converted checkpoint and libtorch are excluded from the archive.

## Design and reading

- [CBCTHub segmentation](https://cbcthub.com/en/features/segmentation) and [tresD Models](https://tresdmodels.com/en/#funciones) informed the review and mesh controls.
- The [NoteBrace manual](https://eprojac.github.io/NoteBrace/) inspired this guide's chapter navigation, search and page outline.
- [DICOM image plane](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.7.6.2.html) defines orientation, position and spacing.
- [FDI charting reference](https://www.ihacpa.gov.au/sites/default/files/2022-08/Clinical%20update%20-%20Dental%20services.pdf#page=4) explains two-digit tooth notation.

Molaris is an independent project. These sources and their authors do not certify or endorse the viewer.
