# Optional anatomy worker

This component estimates tooth locations and labels. It is independent of the CPU-based ×4 display model. You can run Molaris, try the real demo, edit masks and work with imported FDI labels without it.

## Before you start

Check the [UniversalLab model release](https://github.com/DCBIA-OrthoLab/SlicerAutomatedDentalTools/releases/tag/UNIVERSALLAB_MODEL) and [upstream licensing discussion](https://github.com/DCBIA-OrthoLab/SlicerAutomatedDentalTools/issues/263). This repository provides the worker source and conversion code. It does not grant a license for third-party weights. Obtain the original files separately if their terms allow your use. Never install a worker or model supplied with an untrusted scan.

Use a matching Rust and MSVC development environment and Python 3.11–3.13. The tested configuration is Windows x64, Python 3.13, NumPy 2.x, PyTorch 2.6.0 with CUDA 12.4, tch 0.19.0 and dynamic-network-architectures 0.4.4.

## Build on Windows

Run the following in PowerShell from a checkout named Molaris. Use a fresh virtual environment outside the repository. Choose the [PyTorch wheel](https://pytorch.org/get-started/previous-versions/) for the hardware on which you run the viewer. The example uses the CUDA 12.4 wheel.

```powershell
$venv = Join-Path $env:LOCALAPPDATA "Molaris-Python"
python -m venv $venv
$python = Join-Path $venv "Scripts\python.exe"
& $python -m pip install torch==2.6.0 torchvision==0.21.0 --index-url https://download.pytorch.org/whl/cu124
& $python -m pip install "numpy>=2,<3" dynamic-network-architectures==0.4.4
$env:LIBTORCH = & $python -c "import torch, pathlib; print(pathlib.Path(torch.__file__).parent)"
$env:Path = "$env:LIBTORCH\lib;$env:Path"
cargo build --release --locked --manifest-path neural/Cargo.toml
.\neural\target\release\molaris-infer.exe --probe
```

The probe reports CUDA availability. CPU inference uses float32 and may need substantial memory and time. The worker selects CUDA automatically when available.

## Prepare the model

Place the original `dataset.json`, `plans.json` and `checkpoint_final.pth` in one trusted local input directory, without renaming or modifying the contents. Use a new empty runtime directory. The converter checks all three SHA-256 digests, uses the weights-only loader, traces the inference graph and checks it with a different tensor shape.

```powershell
$inputFiles = "D:\Models\UniversalLab"
& $python neural/prepare.py $inputFiles runtime
Copy-Item -LiteralPath .\neural\target\release\molaris-infer.exe -Destination .\runtime
cargo run --release --locked -- "D:\Studies\Example\Data"
```

Select **Teeth → Run local analysis**. For the portable version, the complete runtime belongs in `Molaris/runtime` alongside the installed executable. Preserve the virtual environment. Set **LIBTORCH** to the torch package directory in the PowerShell process you use to launch Molaris. No system-wide PATH change is required.

## What the adapter does

The host samples a 115.2 × 115.2 × 96 mm region centred near the estimated arch. The worker receives a little-endian scalar array over stdin, checks its installed model hash and resamples to a 0.4 mm grid. It runs eight overlapping windows and blends class scores with a Gaussian weight. The worker streams uint8 class IDs back to the viewer. No DICOM identifiers or network requests are part of this protocol.

The result covers up to 52 tooth positions, two jaws and a canal class within the crop. The host keeps eligible components and tests bilateral consistency. The pipeline can miss, split or merge teeth, especially with mixed dentition, crowding, partial coverage or metal artifacts. It does not establish tooth health. The optional shape checks in [defects.rs](../src/dental/defects.rs) are separate heuristics.

See [the manual](https://olegjakushkin.github.io/Molaris/worker.html) for cache and geometry limits.
