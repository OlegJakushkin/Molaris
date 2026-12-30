Teeth and surfaces | Tooth numbering

The tooth map uses [two-digit FDI numbers](https://www.ihacpa.gov.au/sites/default/files/2022-08/Clinical%20update%20-%20Dental%20services.pdf#page=4). Read the first digit as the quadrant and dentition, then the second as the position from the midline. All sides refer to the patient.

## Choose a number

Select a tile to look up its position and usual predecessor or successor. The reference chart includes all 52 positions. The in-app map only enables positions with a label.

<div class="chart" role="group" aria-label="Interactive FDI tooth reference">Permanent quadrants run from 1 to 4 and primary quadrants from 5 to 8. Count outwards from the midline.</div>

| Patient's side | Permanent | Primary |
|---|---|---|
| Upper right | 11–18 | 51–55 |
| Upper left | 21–28 | 61–65 |
| Lower left | 31–38 | 71–75 |
| Lower right | 41–48 | 81–85 |

For example, 55 is a primary second molar. Its usual successor is the permanent second premolar, 15. The permanent first molar, 16, is a separate tooth behind it. A single digit like “5” is ambiguous.

## Use the tooth map

Select **Teeth**. If labels are available, choose a tile or click a visible crown in 3D. **All**, **Primary**, **Adult** and **Isolate** change visibility. Use the jaw controls to hide one arch. Enable **FDI numbers in 3D** or turn off **Color overlay on slices** to compare with the scan.

%%map The count includes possible developing teeth. The demo has a partial lower field and illustrates how a missing label differs from a missing tooth.

The anatomy model can swap nearby teeth, merge overlapping structures and miss small developing teeth. Compare multiple planes before using a label. A warning about left and right disables the automatic contact guide. [Set up the optional worker](worker.html) if you want to estimate a new map.

## Open an existing map

In **Teeth**, choose **Open FDI mask…**. If a map is already active, find the button under **More regions and editable copies**. The demo uses its built-in labels. For an external file, open the corresponding DICOM study first.

- Supply a 3D unsigned 8-bit, single-file NIfTI-1 image, plain or gzip-compressed. A zero is background. Every other value must be a valid two-digit FDI number.
- Keep the source dimensions, orientation and voxel centres. The reader checks the RAS sform in millimetres across the field. It rejects scaled labels and a spatial mismatch.
- Use **Export → All FDI suggestions** for a compatible file. A manual segment ID or a neural class index does not identify an FDI tooth.

Geometry cannot prove that a file belongs to the same person. Confirm the source, then compare the outlines on the actual scan. The reader keeps the largest eligible connected region per tooth, omits tiny regions and reruns the signal checks. External labels stay in memory and leave the local suggestion cache unchanged.
