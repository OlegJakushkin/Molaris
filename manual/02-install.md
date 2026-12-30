Getting started | Install on Windows

The Windows x64 build runs from an extracted folder. A separate runtime is only needed to generate new tooth labels with the optional anatomy model.

<div class="buttons"><a class="btn primary" href="@repo/releases/latest" rel="noreferrer">@icon-download@ Get the latest release</a><a class="btn" href="build.html">Build from source @icon-arrow@</a></div>

## Start the viewer

1. Download the Windows x64 ZIP from the project releases. If a checksum is provided, compare it with the PowerShell command below.
2. Extract the ZIP into a new, writable folder you control. Keep any bundled licenses and the manual with the executable.
3. Start **Molaris.exe**. Choose **Try demo** to explore the included public example or **Open** to select a scan folder.

```powershell
Get-FileHash .\Molaris-v0.3.0-windows-x64.zip -Algorithm SHA256
```

The project supplies an unsigned build. Review the source and download location before running it. Follow your organization's software policies.

## What comes with it

The viewer includes slice and volume navigation, arch reconstruction, measurements, editable masks, tooth meshing, the public demonstration and the ×4 model. They run locally.

To use **Teeth** on another study, install the [optional worker](worker.html) or open a matching [FDI label map](numbering.html#open-an-existing-map). The demo already has precomputed labels. A normal DICOM folder opens without a worker.

## Graphics and memory

The standard renderer uses wgpu. If the window fails to appear or a 3D pane stays blank, close the viewer and start compatibility mode from the extracted folder.

```powershell
.\Molaris.exe --compat
```

A 512 × 512 × 500 volume alone takes about 250 MiB as 16-bit data. Label maps, graphics textures and surface extraction need additional memory. Start with one tooth and a light mesh on a computer with limited memory.

## Keep the viewer separate

Use **Open** to read a disc or removable drive. The app can also discover a nearby **Data** folder automatically. Keep the runtime and cache on a trusted, private drive where you have write access. Opening the local manual requires only a browser and the extracted **docs** folder.
