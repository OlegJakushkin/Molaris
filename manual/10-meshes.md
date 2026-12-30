Teeth and surfaces | Tooth meshes

Build an indexed triangle surface from the tooth label, then choose the amount of simplification, smoothing and subdivision. Each tooth remains a separate part in a group.

%%whole The public example shows 31 estimated regions, including developing teeth. The lower field ends before several root tips.

## Build one tooth

Select a number in **Teeth** and choose **Mesh tooth**. For a group, choose a jaw or dentition filter and click **Mesh shown**. Drag to orbit, right-drag to pan and use the wheel to zoom. Presets at the top restore standard views.

If you enable a contact guide or seed before meshing one tooth, the visible selection is projected onto its surface. Interior voxels are only visible in the source sections or as a separate segment.

%%surface The colored patch shows the side of the upper left first permanent molar facing the adjacent premolar. Its shape comes from a geometric guide.

## Choose surface settings

| Setting | Effect |
|---|---|
| Base tessellation | Light, Medium and Fine reduce the face count. Native keeps the original triangles. |
| Taubin | Alternates smoothing and compensation to limit shrinkage. |
| Windowed sinc | Smooths high-frequency variations in the surface. |
| Loop subdivision | Splits each triangle into four and repositions vertices. Two levels create 16 times as many faces as the chosen base. |
| Triangle edges | Shows the topology without changing the underlying data. |

Choose **Build mesh** to apply the settings. Use **Raw** to compare against the unsmoothed extraction. The details panel reports source and preview face counts, closed shells and volume change. Simplifying and smoothing may move edges. Subdivision adds samples to the surface, with no increase in scan resolution.

## Internal regions and projections

Choose **Low signal** for a [contact](regions.html#compare-local-signal) and select a reference percentile. **Mesh tooth** shows a violet footprint of the selected cells on the exterior using the shortest paths to the mask boundary. The footprint does not show depth. **Mesh region** opens the internal selection on its own, initially without smoothing or subdivision. Both exports use the original patient coordinates. The projection is only a visual aid.

%%projection The violet patch on the public example shows where lower-signal cells project onto the surface. Its extent depends on the reference percentile and the estimated mask.

## Save a surface

Choose **PLY** for vertex color, **OBJ** for a general mesh workflow or **STL** for geometry. Reopen the exported file to check orientation, scale and detail. Exported scan surfaces use patient LPS coordinates in millimetres. STL has no embedded unit field.

A closed surface may include an artificial cap where a source label reaches the scan boundary. Closure and low volume drift cannot establish clinical accuracy or suitability for fabricating a device.
