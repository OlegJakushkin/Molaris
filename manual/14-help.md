Reference | Troubleshooting

Begin with the public demo. If it opens, you can check scan format, cache and model setup separately from the graphics driver.

## No window or blank volume

Start the extracted app with `--compat`. Check that the graphics driver supports the selected backend. Try **Slices** before 3D. Reduce the number of open studies and use a lighter mesh if memory is low.

## No slices found

Choose the folder that contains the actual DICOM images. Copy the complete directory structure from removable media if it is difficult to read. A launcher or project file alone contains no usable image stack.

## Inconsistent or missing planes

Verify that the correct series is selected. Look for skipped images, duplicate planes, changes in spacing or unrelated acquisitions. Request a fresh single-frame axial export if the study is incomplete. Editing headers or filling gaps can silently alter geometry.

## No tooth labels

The demo includes labels. New clinical scans need a compatible [FDI mask](numbering.html#open-an-existing-map) or the [optional worker](worker.html). Check that the model checksum matches, that the worker can start and that the cache directory is writable. A crop that misses the arch, an unusual orientation or a partial field can prevent reliable numbering.

## The contact is missing

A pair needs two eligible neighbouring crown estimates on the same side and jaw at similar heights. An unerupted successor can be too far from the contact plane. If no pair qualifies, use **Overview → Segments** to examine the region manually.

## The mesh looks different

Compare **Raw** and **Build mesh**. Check the original label against multiple slices. A smooth shell can conceal steps, gaps and cropped tips. If a surface takes too much memory, isolate a single tooth, choose **Light** and turn subdivision off.

## Report an issue

Include the app version, operating system, graphics mode and steps that reproduce the issue on the demo. [Open an issue](@repo/issues) only after checking any logs and captures for private information.
