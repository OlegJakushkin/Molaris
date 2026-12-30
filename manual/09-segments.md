Teeth and surfaces | Edit segments

A segment is a set of voxels with a name and color. It can hold a manually traced boundary, a range of intensities, or an editable copy of an estimated region.

## Start a selection

In **Overview**, use the **Segments** tab. Select an active label. Choose **Paint** to add pixels on the current slice or **Erase** to remove them. Change the physical brush radius before tracing a narrow feature.

If you already have a tooth map, select a tooth and choose **Edit a copy**. **More regions and editable copies → Copy visible to Segments** copies the visible labels. Use **Edit 3D region** for a smaller [contact or seed selection](regions.html). Copies preserve occupied manual labels.

## Use intensity limits

Set **Minimum** and **Maximum**. Turn on **Preview range in slices** to inspect what falls inside the range. Restrict the clip box before selecting a dense object next to another tooth.

- **Grow** starts at a point and searches the connected region within the chosen range and radius.
- **Add range to segment** takes unlabelled voxels meeting the limits inside the clip box, including disconnected pieces.

Scanner values and artifacts vary. There is no universal threshold for enamel, dentin or decay. Confirm the result across all three planes.

## Check the boundaries

Use **Show labels** and **Overlay** to reveal the underlying scan. **Isolate labels in 3D** shows selected objects without the surrounding density rendering. The volume in the segment list is voxel count times voxel volume. Its precision depends on the source resolution and the boundary choice.

## Save a copy

Use **Ctrl + Z** or **Ctrl + Y** to step through edits. **Ctrl + S** saves a workspace. Use **Export → Manual label map** for a NIfTI mask or **Active manual segment** for an STL surface. Keep the matching scan with your workspace.
