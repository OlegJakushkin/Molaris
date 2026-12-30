Teeth and surfaces | Contacts and regions

Use a contact to find a side of a crown. Use a seed or an automatic flag to select actual voxels. Each overlay answers a different question.

%%contact Select a tooth and a neighbour, then switch between the along-arch, cross and axial sections.

## Locate a surface

Select a tooth, choose a pair such as **25–26**, then choose **To 25**. The guide highlights the part of 26 that faces 25. Switch to **Off** to compare with the original slice. Use the outline control to check the estimated boundary. Scroll to step through neighbouring sections.

A contact guide uses the outer 1.2 mm of the estimated tooth inside a fixed, curved area. Its orange color and thickness are display choices. A separately registered report can label a restoration in turquoise. The guide itself makes no claim about decay, existing fillings or the extent of tissue loss.

## Extract a connected region

1. Choose **Seed** and click inside the selected tooth on the oblique section.
2. Adjust **Signal tolerance** to accept values closer to or farther from the clicked value. Reduce **Search radius** to avoid growing across much of the crown.
3. Step through neighbouring sections. The purple region follows connected source voxels in the selected tooth. Change the seed and check whether the result is stable.
4. Choose **Edit 3D region** to create a manual segment or **Mesh tooth** to color the part touching its surface.

The grow tool visits six face-connected neighbours at a time. A point outside the selected label is refused. The tooth mask can exclude missing tissue. A region inside a crown may capture normal pulp or an artifact and may never reach the mesh surface.

## Extract an image cue

Under **Experimental image cues**, select an entry to jump to its supporting slices. Choose **Extract cue** to copy its exact sample set into **Segments**. A surface opening can include air outside the predicted label. A bright-material cue is a reason the other checks were skipped.

| Cue | What the rule checks |
|---|---|
| Cavity-like pocket | A local opening with a brighter rim and floor |
| Larger crown defect | An opening with greater spatial extent |
| Crown discontinuity | A gap between two substantial dense crown regions |
| Dense material | Very bright voxels that can obscure nearby structure |
| Partial region or limited contrast | Insufficient coverage or separation to run the check |

These are unvalidated shape and intensity rules. They do not assign probabilities or clinical severity. Grooves, partial volume and streak artifacts can trigger them. Decay inside dentin or beside a filling may be missed. A zero count cannot clear any tooth. The [ORCA and EFCD consensus](https://doi.org/10.1007/s00784-024-05597-3) describes limitations of radiographic methods for detecting caries.

## Keep sources separate

A compatible local report can add a **Report** view. A linked **Sketch** belongs to one 2D plane. It has no measured depth. Use [the registration format](formats.html#report-companion) to see how matching is checked.

Select **Edit 3D region** to copy a contact locator or signal selection to a free label. Existing manual voxels are protected. Use **Ctrl + Z** to undo the import. Save a [workspace](privacy.html) to keep edits after closing.
