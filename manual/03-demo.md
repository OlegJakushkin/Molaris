Getting started | Try the real scan

Start with a real cone-beam CT example and its estimated tooth labels. You can explore the full workflow without importing a study or installing the optional worker.

## Open the demo

Choose **Try demo** on the start screen or run the command below. The status bar identifies the public STS-Tooth example.

```powershell
.\Molaris.exe --demo
```

%%map Select a numbered tile to follow one tooth in the other panes. Amber identifies a primary tooth suggestion.

## Inspect a contact

1. In **Teeth**, select **26** in the upper permanent row. It is the upper left first permanent molar in the patient's orientation.
2. Select **25–26** below **Mesh tooth**. Choose **To 25**. The colored region follows the side of 26 facing the adjacent tooth.
3. Use the section's outline button to reveal estimated tooth boundaries. Scroll to compare several nearby sections. Choose **Off** to see the underlying intensity values.
4. Choose **Mesh tooth** to see where that selection reaches the tooth surface. Drag to orbit. Select **Back to scan** to continue.

%%contact The contact guide marks the side toward 25. It has a fixed thickness and cannot show how deep a defect extends.

## Compare the signal at a contact

Select **Low signal** under **To 25**. Choose **P10**, then **P25**. More cells qualify as the threshold increases. **Find on section** moves to the chosen area. Pick **Mesh region** for the internal samples or **Mesh tooth** for a projection onto the exterior.

%%signal Violet marks lower values relative to nearby layers of this crown. The region can change with the threshold even when the scan stays the same.

Read [how the comparison works](regions.html#compare-local-signal) before interpreting the numbers. A similar pattern can appear in ordinary anatomy or beside very bright material.

## Compare the same place

Click a point on an original slice and press **4**. The two panes show the source data and the estimated finer grid. Change the left pane to **Trilinear** to compare ordinary interpolation. Press **Esc** to return.

## What changed in this example

The source is [Wang et al., STS-Tooth](https://doi.org/10.5281/zenodo.10597292), ROI_L_008, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Molaris keeps the dental arch, adds light noise and quantizes the values. Tissue beyond the narrow arch fades to black. Some lower roots extend beyond the image. The example illustrates what **Skipped · partial region** means.

The [demo recipe](@repo/tree/main/demo) records the transformation and input hash. This example contributed training patches for the ×4 model. The [model evaluation](detail.html#evaluation) uses separate volumes.
