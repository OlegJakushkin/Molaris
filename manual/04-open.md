Viewing scans | Open a scan or model

Choose the directory that contains the image slices. A manufacturer's installer or bundled viewer is unnecessary when the original DICOM files are present.

## Find the images

- Select **Open** or press **Ctrl + O** and choose the scan folder. A typical disc has a **Data** directory with nested folders.
- Drop a folder or a single DICOM image onto the window. A selected image helps identify its series. The reader looks for the remaining slices.
- A `Default.npj`, `SUID.ini` or `DICOMDIR` file can point the viewer toward the surrounding directory. Molaris discovers the DICOM images there. It does not decode a proprietary project in isolation.

%%overview A single location appears on three perpendicular slices and a volume rendering. The lower edge of this public example is cropped.

## Verify the series

Check the image dimensions, slice count, physical spacing and orientation. Where multiple series are available, use the series selector to review the intended one. A scout or short acquisition may show only part of the arch.

The reader groups series by identifier, orders slices using patient positions and accounts for rescale slope and intercept. It checks for inconsistent dimensions, orientation, duplicates, gaps and shifts. Read any skipped-file warning before working with a volume.

## Supported inputs

| Input | Expected form |
|---|---|
| DICOM | A regular, single-frame, monochrome stack with 8- or 16-bit samples, axial orientation close to DICOM left and posterior, and usable patient geometry |
| Mesh | STL, OBJ or PLY containing a triangulable surface. Inspect imported units before measuring. |
| Workspace | A saved .molaris file restored with its matching source volume |
| Tooth labels | A native-grid 3D NIfTI-1 FDI mask opened under **Teeth** |

Enhanced multi-frame DICOM, arbitrary oblique stacks, proprietary encrypted data and standalone NIfTI intensity volumes are outside this release. For a rejected study, request a conventional single-frame axial DICOM export from the imaging centre.

## Open a model

Choose the file icon or drop an STL, OBJ or PLY file into the window. Use the preset views across the top and drag to orbit. PLY can preserve the vertex colors written by Molaris. For a surface linked to a scan, see [Tooth meshes](meshes.html).
