Reference | Privacy and files

The desktop viewer reads scans locally. Opening a file, calculating a mesh or using the bundled 4× model needs no account or upload. A saved result can still reveal sensitive anatomy.

## Where data goes

| Location | Contents |
|---|---|
| Original study | Source files read by the viewer. Keep these intact. |
| Molaris/cache | Compressed masks derived by the optional tooth worker. Their names come from a hash of the series, geometry, crop and voxels. |
| Molaris/runtime | Optional program, model and checksum installed by the operator. Keep this directory trusted. |
| Molaris/Review | Optional local, scan-specific report companion. It may include sensitive clinical notes. |
| Chosen export folder | Workspaces, screenshots, label maps, surfaces, estimates and measurements saved explicitly. |

In the portable build the **Molaris** directory is next to the executable. For a Cargo build in a checkout named Molaris, the package root serves as that directory. To discard the derived cache, close the viewer and remove the relevant cache file. Keep the original scan and any wanted edits.

## Save and reopen

Press **Ctrl + S** to write a .molaris workspace. It stores view settings, the arch, manual labels and measurements. Open the same original series and use **Ctrl + L** to restore the file. A workspace is separate from the scan. Export a tooth map separately if you need to preserve a particular prediction.

## Pick an export

- **Entire scan** writes source intensity values and geometry in a NIfTI volume. **All FDI suggestions** and **Manual label map** write different label conventions.
- **Measurements** and **Tooth review** write CSV tables. Inspect uncertain labels and skipped regions alongside the images.
- **Capture** writes a PNG of the application. **Save estimate** in the comparison view creates a separate 4× NIfTI volume.
- **STL**, **OBJ** and **PLY** preserve geometry. Use PLY when vertex color matters.

## Share carefully

> **A cropped image may still identify someone.** A screen capture can contain burned-in text or report text. Teeth, jaw geometry, notes and caches can also identify a study. Removing names or adding noise alone is insufficient.

Use the public demo for bug reports and tutorials. Keep clinical material out of repositories, synchronized folders and issue attachments unless you have a suitable review and authorization process.

## This manual

Search runs in the browser. A local setting remembers your theme where storage is available. The manual loads no analytics or third-party fonts. You can open the extracted **docs/index.html** offline. Clicking a link to an external reference or GitHub opens that site under its own privacy terms.
