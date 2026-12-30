Teeth and surfaces | 4× dental detail

The built-in 3D network estimates a finer grid for one small region at a time. The native data remain available on the left for comparison.

<figure><div class="swipe"><img width="540" height="382" src="assets/native.webp" alt="Original voxels of the public dental demo"><img width="540" height="382" src="assets/estimate.webp" alt="4× estimate of the same region"><span class="a">Source</span><span class="b">4× estimate</span><div class="line"></div><input type="range" min="0" max="100" value="50" aria-label="Reveal original voxels or the 4× estimate"></div><figcaption>Drag the divider or use the arrow keys to compare the same location on the modified public STS-Tooth demo.</figcaption></figure>

## Open the comparison

Click a point in the original study. Select **4×** in the tool rail or press **4**. The app processes a crop of up to 64 × 64 × 64 native voxels around the crosshair. No network connection or external runtime is required.

- Switch between **Axial**, **Coronal** and **Sagittal**. Scroll or use the arrow keys to step through the estimated grid.
- Use **Voxels** to see the original sampling or **Trilinear** to compare interpolation. Click to choose a zoom centre. Try **Fit**, **2×** and **3×**.
- **Save estimate** writes a separate floating-point NIfTI file. **Esc** returns to the source study.

%%estimate A smaller numerical grid step does not establish a higher physical resolution.

## How it works

Each input voxel becomes four samples along each axis, for 64 estimates in total. A 3D convolutional network predicts corrections to trilinear interpolation. Each block is adjusted so its average stays close to the source value. Outlying centre intensities are copied. The viewer keeps these generated values separate from the original data, automatic checks, segments, meshes and measurements.

## Evaluation

The [model card](@repo/tree/main/superres) reports a simulation on 320 patches from four held-out public volumes. Each input was produced by averaging blocks of an existing dental scan. The experiment compares reconstruction error with ordinary and mean-corrected interpolation. In this simulation the model's mean absolute intensity error was 71.98, compared with 93.70 for mean-corrected trilinear interpolation and 118.93 for ordinary interpolation. With added coarse-grid noise the same errors were 83.88, 101.36 and 120.72.

An [additional evaluation](@repo/blob/main/superres/replication.json) screened for duplicate files and tested 320 more patches from the same dataset. Mean absolute error was 69.56 for the model and 85.44 for mean-corrected interpolation.

The [weights](@repo/blob/main/superres/dental-x4.bin), [training script](@repo/blob/main/superres/train.py) and [full results](@repo/blob/main/superres/benchmark.json) are public.

> **Interpret the original acquisition.** Noise, reconstruction artifacts and motion behave differently from averaging. A network can introduce repeating patterns, hide defects or invent fine edges even when each voxel average is preserved. There is no validation for disease detection or treatment planning.
