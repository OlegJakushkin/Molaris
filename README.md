<img src="docs/assets/mark.svg" width="72" height="72" alt="Molaris">

# Molaris

An offline dental CT and mesh viewer built in Rust. Open a local DICOM folder, trace a tooth across three planes and a curved panorama, then export an editable mask or a subdivided surface.

[Windows x64 download](https://github.com/OlegJakushkin/Molaris/releases/latest) · [User manual](https://olegjakushkin.github.io/Molaris/) · [Feature index](docs/FEATURES.md) · [Open ×4 model](superres/README.md)

[![Molaris showing a public dental study in 3D, a curved panorama, three linked sections and an FDI chart](docs/assets/demo-map.webp)](https://olegjakushkin.github.io/Molaris/demo.html)

*The demo uses a cropped, lightly noised [STS-Tooth](https://doi.org/10.5281/zenodo.10597292) scan by Wang et al., with estimated labels. [Source and modifications](demo/README.md) · [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).*

> **For visualization and research.** Molaris has no clinical validation. Tooth numbers, crown flags, generated voxels and surface boundaries can be wrong. An unmarked tooth can still need care. Use the original images and a clinical examination for dental decisions.

## Open a study

Extract the [Windows archive](https://github.com/OlegJakushkin/Molaris/releases/latest) to a writable folder and run **Molaris.exe**. Use **Try demo** for an included real study. Select **Open** to browse a DICOM directory or drag a scan or mesh onto the window. A nearby **Data** folder can be discovered at startup.

```powershell
.\Molaris.exe --demo
.\Molaris.exe --demo --tooth 26 --site 25 --guide
.\Molaris.exe --demo --mesh 26 --site 25
.\Molaris.exe --demo --tooth 26 --site 25 --contrast 15 --guide
.\Molaris.exe --demo --mesh 26 --site 25 --contrast 15 --region
.\Molaris.exe "D:\Studies\Example\Data"
```

The app expects a regular axial stack of single-frame grayscale DICOM slices with position, orientation and spacing. It groups separate series and checks geometry before display. A proprietary project alone is insufficient. See [Supported inputs](https://olegjakushkin.github.io/Molaris/open.html) for formats and limits. Try `--compat` if the graphics backend fails.

## Explore the tools

| Workspace | What you can do |
|---|---|
| Overview and slices | Link axial, coronal and sagittal planes, change window and level, clip a 3D volume, measure distances and angles |
| Panorama | Fit a nine-point arch, change the projection slab and inspect perpendicular sections |
| Teeth | Select primary and permanent FDI positions, compare estimated contours against raw voxels, isolate a tooth or jaw |
| Regions | Locate a contact, grow a six-connected region, copy the samples behind an image cue, paint, erase and undo |
| Meshes | Adjust tessellation, use Taubin or windowed-sinc smoothing, apply up to two Loop subdivision levels, save PLY, OBJ or STL |
| 4× detail | Compare native voxels or trilinear interpolation with a locally generated 3D crop and save a separate estimate |
| Export | Write PNG captures, CSV measurements, NIfTI volumes and masks, surfaces or a local .molaris workspace |

[![Contact review on the modified public STS-Tooth example](docs/assets/demo-contact.webp)](https://olegjakushkin.github.io/Molaris/regions.html)

An orange contact band locates the surface facing a neighbour. Its depth is fixed. **Low signal** compares acquired samples with other parts of the same crown at a similar height and depth. Switch between four cutoffs. Use **Mesh region** to extract the internal samples or **Mesh tooth** to project color onto the outside. [Inspect the algorithm](src/dental/contrast.rs) or [export the masks, ranks and surfaces](https://olegjakushkin.github.io/Molaris/formats.html#signal-comparison-exports).

**Seed** extracts a connected signal region within a tooth. **Extract cue** copies the native samples behind an experimental shape check. None of these establishes the boundary of a cavity.

## Two separate model workflows

**4× display model.** A small [open-weight 3D CNN](superres/README.md) runs directly in Rust on the CPU. The repository includes the training and evaluation scripts, pinned public source hashes, model binary and PyTorch reference fixture. Each input voxel produces 64 estimates. The result stays separate from the original volume, measurements, masks and crown checks.

**Anatomy labels.** The demo includes tooth suggestions. For a new study, open a matching native-grid uint8 FDI NIfTI mask or [install the optional Rust worker](neural/README.md) and obtain the upstream UniversalLab model under its own terms. The checkpoint, converted model and libtorch are excluded from the release. The crown checks are separate geometric and intensity rules. They have no calibrated sensitivity, specificity or probability output.

## Build and test

The tested desktop target is Windows x64 with the MSVC C++ build tools and Windows SDK. Install [rustup](https://rustup.rs/) first. The checkout includes a toolchain pin and lockfiles. The viewer and demo need no Python installation.

```powershell
git clone https://github.com/OlegJakushkin/Molaris.git
Set-Location Molaris
cargo build --release --locked
cargo test --release --locked
.\target\release\molaris.exe --demo
```

For development, install **rustfmt** and **clippy** through rustup. Run `cargo fmt --all -- --check` and `cargo clippy --release --locked --all-targets -- -D warnings`. [Build notes](https://olegjakushkin.github.io/Molaris/build.html) cover the source tree and static documentation. The offline manual starts at [docs/index.html](docs/index.html).

## Keep study data private

The viewer processes data on the local computer. The optional worker writes derived label caches. Workspaces, tooth shapes, notes, screenshots, masks and exports can identify someone even when names have been removed. Keep them outside the checkout. Use the public demo when opening issues. [Privacy and file locations](https://olegjakushkin.github.io/Molaris/privacy.html)

## Origins and licensing

Molaris adapts [TextureCraft 0.7.4](https://github.com/storytold/texturecraft) and [craft-libs](https://github.com/storytold/craft-libs). It retains camera, geometry, mesh, view-mapping and interface code. The painting stack, baking, material graph, launcher, network control and updater were removed. [CBCTHub](https://cbcthub.com/en/features/segmentation), [tresD Models](https://tresdmodels.com/en/#funciones) and the [NoteBrace manual](https://eprojac.github.io/NoteBrace/) informed the workflows and guide.

- Original software is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- The [public demo and its screenshots](demo/LICENSE-CC-BY-4.0) and the [dental ×4 weights](superres/LICENSE-CC-BY-4.0) carry CC BY 4.0. Cite [Wang et al., Scientific Data 12, 117 (2025)](https://doi.org/10.1038/s41597-024-04306-9).
- Third-party material retains its original terms. See [NOTICE](NOTICE), the vendored licenses and [font notices](licenses/fonts).
