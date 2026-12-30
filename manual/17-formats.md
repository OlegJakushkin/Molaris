Development | CLI and formats

The executable accepts a scan directory, a DICOM image, a model file or the bundled demonstration. Use quotes around paths containing spaces.

## Examples

```powershell
.\Molaris.exe "D:\Studies\Example\Data"
.\Molaris.exe --demo --view panorama
.\Molaris.exe --demo --tooth 26 --site 25 --guide
.\Molaris.exe --demo --mesh 26 --site 25
.\Molaris.exe --demo --mesh all
.\Molaris.exe --demo --tooth 14 --sr4
.\Molaris.exe --demo --size 1512x982 --snapshot demo.png --close-after-snapshot
```

**--demo** takes precedence over folder discovery. For a normal study, **--tooth** and **--mesh** need an existing label cache. **--guide** enables estimated boundary contours. **--site** selects the neighbouring tooth. **--sketch** requires a registered local drawing.

A capture includes everything visible in the window. Use a dedicated output path. Use the demonstration for public examples.

## Coordinates

The source uses a zero-based grid in code. X varies fastest, followed by Y and Z. The first voxel centre is the DICOM origin in LPS millimetres. NIfTI uses a millimetre RAS sform with the first two physical axes reversed. CSV locations labelled as one-based match the viewer footer.

A manual mask stores segment IDs. A tooth-map export stores two-digit FDI values and zero background. A 4× export is a floating-point estimate with a different affine and a warning in the header. [Export code](@repo/blob/main/src/export.rs) describes the writers.

## Report companion

An optional **Review/study.json** under the app data root associates a pre-registered report with a scan. The app checks version 1, SHA-256 of the source intensity array, dimensions, spacing, origin and axis alignment. It accepts up to 52 distinct tooth entries and a file of at most 512,000 bytes.

An entry includes a two-digit number, page reference, short summary and question. Three planes appear in the order **arch**, **cross**, **axial**. The centre is one-based. Right and down vectors span a full square section in voxel units. Optional sites identify adjacent teeth. An optional drawing is bound to one plane.

The app does not import arbitrary PDF text. The [data structure and checks](@repo/blob/main/src/dental/report.rs) and [synthetic tests](@repo/blob/main/src/ui/tests.rs) document the format. Matching a plane establishes correspondence only. It cannot verify a reported diagnosis.

## Signal comparison exports

Try the [contact filter](regions.html#compare-local-signal) on the public demo, or pass the path to a scan with a matching cached tooth map. Use a new output directory. List one or more pairs as `tooth-neighbour`. When no pairs are supplied the example uses the linked report sites, if available.

```powershell
cargo run --release --locked --example contrast -- demo .\comparison 26-25
```

- **contacts.csv** lists each measurable side, the count of eligible samples, a bright-material warning and counts at four thresholds. A mask ID of zero means the surface was outside the requested list.
- **reference.csv** lists one-based source positions in the selected bands, intensity, layer and reference counts. A sample passes P15 when fewer than 15 percent of its reference values are at or below its intensity. Connected filtering follows this test.
- **Low-signal-P10.nii.gz**, **P15**, **P20** and **P25** store mask IDs on the original grid. All four masks use the same IDs. The selections are nested.
- Each nonempty **P15** selection produces an internal PLY and a PLY of the tooth with projected color. Load both in the same patient LPS frame. Their geometry and volume have no verified clinical meaning.

The [export example](@repo/blob/main/examples/contrast.rs) never reads the 4× estimate. Keep any outputs from personal scans private.

## Rust examples

The examples use explicit input and output paths. Keep derived files outside the checkout. Check the source of each [example](@repo/tree/main/examples) for its arguments.

```powershell
cargo run --release --locked --example check_scan -- "D:\Studies\Example\Data"
cargo run --release --locked --example four_x -- "D:\Studies\Example\Data" "D:\Output\Estimate.nii.gz"
```
