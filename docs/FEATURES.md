# Molaris implementation plan and feature index

Molaris 0.3 opens a local dental CT from its original folder, links slice and 3D views, and exports derived files on request. The source media stay read-only. The viewer is for exploration and visualization. It has no clinical validation.

## Build order and acceptance checks

| ID | Priority | Work | Acceptance check |
|---|---|---|---|
| A1 | 1 | Strip TextureCraft to the desktop shell, camera, picking, mesh readers, view mapping, icons and styling | Rebuild in a separate source directory without any scan files or painter assets |
| A2 | 1 | Identify a DICOM series by its headers, decode and apply rescale | Compare every voxel and the geometry against an independent reader |
| A3 | 1 | Open from the portable executable, a folder, a single DICOM path, or drag and drop | Test from a different working directory and a path containing Cyrillic characters |
| A4 | 1 | Validate acquisition geometry | Sort by patient position, keep unrelated series separate, reject duplicate, shifted or missing planes |
| V1 | 1 | Axial, coronal and sagittal views | Check physical aspect, orientation letters, slice index and linked crosshairs |
| V2 | 1 | Window and level, invert, zoom, pan, fit, full pane, scroll | Try each tool on the local scan, including the ends of the stack |
| V3 | 1 | 3D volume, orbit, orthographic views and adjustable density | Compare 3D landmarks to the slices and verify hardware rendering |
| V4 | 2 | Sectioning and clipping | Expose internal structure without altering the source volume |
| D1 | 2 | Curved panoramic reformat and cross section | Move the arch on an axial image and inspect the corresponding reconstruction |
| D2 | 1 | Local mixed-dentition tooth segmentation with the UniversalLab model | Check model integrity, LPS orientation, labels and native-grid alignment |
| D3 | 1 | Interactive FDI chart with separate primary (milk) and permanent (adult) teeth | Test 52 unique FDI positions and navigation from a suggestion to original slices |
| D4 | 1 | Experimental automatic review of cavity-like pockets and larger crown defects | Test synthetic controls, overlays and explicit uncertainty, including for unflagged teeth |
| D5 | 2 | Private per-series cache and local review export | Match geometry, identity and voxel content before reusing a prediction |
| M1 | 2 | Length and angle tools with a results list | Test distances using unequal voxel spacing, undo and export CSV |
| S1 | 2 | Threshold visualization and editable colored segment masks | Check selection limits, visibility, measured volumes, undo and redo |
| S2 | 2 | Local connected region and paint and erase tools | Confirm isolated objects remain separate and review the result in 2D and 3D |
| E1 | 2 | PNG capture, binary STL, NIfTI and local workspace files | Reopen the exported image, surface, volume and saved edits |
| T1 | 3 | Open STL, PLY and OBJ models with TextureCraft's mesh stack | Test front, side, color, orbit and picking with known meshes |
| T2 | 1 | Per-tooth and grouped surfaces with selectable tessellation, Taubin or windowed-sinc smoothing and Loop subdivision | Check indexed topology, face counts, volume drift and round trips through STL, OBJ and PLY |
| R1 | 2 | Oblique sections through adjacent teeth and optional registered report planes | Bind sections to matching native data and reject inconsistent coordinates |
| R2 | 1 | Contact bands, six-connected seed regions and editable voxel sets behind automatic cues | Check source-grid membership, neighbour exclusion, protected labels, undo and redo |
| R3 | 2 | Import existing NIfTI FDI maps | Round-trip plain and compressed exports, reject invalid IDs and coordinate shifts |
| R4 | 1 | Compare signal in the contact band with other crown samples, extract the native region and project it onto a tooth | Check shell membership, threshold sensitivity, constant-signal controls, mesh coordinates and overlapping selections |
| N1 | 2 | Offline learned 4× display estimate with source comparison | Match a reference model, preserve voxel averages and the physical crop, run held-out simulated degradation tests |
| Q2 | 2 | Public example with real CBCT structure, artificial noise and explicit provenance | Build without private data, inspect every capture and retain an independent analytic fixture for tests |
| Q3 | 2 | Offline, searchable manual and public release | Check all static links and FDI chart behaviour, verify the downloadable archive |
| Q1 | 1 | Portable Windows build and regression checks | Run tests and launch the packaged application against the unmodified scan folder |

## Scope of the design references

- [TextureCraft 0.7.4](https://github.com/storytold/texturecraft/tree/v0.7.4) supplies Rust source and the desktop interaction model. Its material compiler, baking, texture layers, project format, updater, network control, web app and launcher are outside the viewer.
- [CBCTHub](https://cbcthub.com/en/features/segmentation) informed the color-coded segment list, per-object visibility, 3D review and export. Manually drawn or intensity-based selections have no automatic anatomical interpretation.
- [tresD Models](https://tresdmodels.com/en/#funciones) informed the model navigation, orthographic views, local processing, measurements and export.

## Further work outside this build

Clinical diagnosis and grading of decay, assessment of root or nerve damage, clinical tracing of the mandibular canal, airway or TMJ analysis, orthodontic planning, multi-study registration, print bases and treatment simulation are outside this build. Automatic tooth labels and review flags are experimental. A missed or incorrect label is possible at any position. A visual threshold is an intensity selection and may include unrelated tissue, artifacts or noise.

## Geometry references

- [DICOM image plane](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.7.6.2.html)
- [DICOM linear windowing](https://dicom.nema.org/medical/dicom/current/output/chtml/part03/sect_C.11.2.html)
- [LPS and RAS coordinate systems](https://slicer.readthedocs.io/en/latest/user_guide/coordinate_systems.html)
