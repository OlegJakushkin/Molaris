Getting started | Introduction

Molaris is a desktop viewer for dental CT scans and 3D models. Open a DICOM folder, follow a tooth through linked sections and turn a selection into a mesh. The viewer works offline.

<div class="buttons"><a class="btn primary" href="install.html">@icon-download@ Install Molaris</a><a class="btn" href="demo.html">Explore the demo @icon-arrow@</a></div>

%%map The tooth map links the 3D model, curved panorama and three original planes. This example uses a modified public STS-Tooth scan.

## Start with a question

| Goal | Where to start |
|---|---|
| Open a disc that came with a viewer | [Find the original DICOM slices](open.html) |
| See the same point from several angles | [Navigate a scan](navigation.html) |
| Identify a primary or permanent tooth | [Read the FDI chart](numbering.html) |
| Inspect the space between two teeth | [Follow a contact](regions.html) |
| Save an editable region | [Make a segment](segments.html) |
| Smooth or export a surface | [Build a tooth mesh](meshes.html) |
| Compare voxels at a finer spacing | [Try the 4× viewer](detail.html) |

## What the colors mean

Turquoise and green identify permanent tooth suggestions. Amber marks primary teeth. Selecting a number brings the corresponding region into focus. The same position appears on the linked sections. Faint numbers mean that no label is available.

Orange on a contact view locates a surface. Purple marks a selection made with a seed point. The [region guide](regions.html) explains the difference between a geometric guide, a signal selection and a manual annotation.

## Read the original scan first

> **For visualization and research.** Molaris has no clinical validation. The automatic checks can miss disease and can flag ordinary anatomy. A smooth mesh or a generated image can conceal uncertainty. A dentist should interpret findings alongside symptoms and an examination.

The original image stack stays separate from edits, predicted labels and generated detail. You control the export destination. Read [Privacy and files](privacy.html) before sharing a workspace, capture or model.

## About this manual

The Windows download includes an offline copy. Use the search box or press <kbd>/</kbd> to find a chapter. Select a screenshot to enlarge it. The [source and licenses](credits.html) describe the public demonstration, the open weights and the Rust code adapted from TextureCraft.
