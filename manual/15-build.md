Development | Build from source

Molaris is a Rust workspace with a separate optional inference worker. The Windows x64 release is built with the MSVC toolchain. The standard viewer has no Python or libtorch dependency.

## Windows prerequisites

Install [Rust with rustup](https://rustup.rs/) and the C++ desktop build tools with the Windows SDK. Keep the checkout in a folder called Molaris if you plan to use the development runtime layout. The repository pins a Rust toolchain and includes Cargo lockfiles.

```powershell
git clone https://github.com/OlegJakushkin/Molaris.git
Set-Location Molaris
cargo build --release --locked
.\target\release\molaris.exe --demo
```

The first Cargo run may download crates and the pinned toolchain. Subsequent builds can use **--offline** when dependencies are cached.

## Run the checks

```powershell
rustup component add rustfmt clippy
cargo fmt --all -- --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
```

The suite creates small DICOM fixtures, tests project and mask round trips, checks three-dimensional mesh topology, exercises tooth selection and compares the Rust CNN with a PyTorch reference. The analytic tooth shapes used in regression tests are independent of the public demo.

## Source map

| Path | Purpose |
|---|---|
| src/scan.rs, src/volume.rs | DICOM discovery, decoding and spatial coordinates |
| src/ui, src/render | egui interaction, slices and 3D rendering |
| src/dental | FDI mapping, worker interface, signal cues, local registrations and selections |
| src/meshing.rs, crates/geom | Surface generation, subdivision, camera and picking |
| src/superres.rs, superres | Native inference, weights, training and evaluation |
| neural | Optional libtorch worker and converter |
| demo | Public scan, labels, license and regeneration code |
| manual, docs | Documentation sources and published static pages |

The [feature index](@repo/blob/main/docs/FEATURES.md) lists the implementation priorities and acceptance checks.

## Rebuild the manual

Edit numbered Markdown chapters in **manual**. Their first line defines the sidebar section and page title. The shared styles and behavior live in **docs/assets**. The builder generates HTML, table of contents links and a local search index.

```powershell
python -m pip install -r manual/requirements.txt
python manual/build.py
python manual/check.py
```

Open **docs/index.html** directly or publish the **docs** directory as static files. No server-side code or JavaScript framework is required.

## Package the viewer

In a clean, reviewed checkout, build the release with the locked dependencies. The Windows scripts use Python 3.11 or later and Git. Use a fresh destination outside the checkout.

```powershell
$env:RUSTFLAGS = "--remap-path-prefix=$($env:USERPROFILE)=/build"
cargo build --release --locked
New-Item -ItemType Directory -Path ..\Molaris-dist
python scripts/notices.py ..\Molaris-dist\THIRD_PARTY.txt
python scripts/package.py ..\Molaris-dist
```

The packaging script takes the executable, notices and selected tracked documentation and license files. It verifies the ZIP contents and writes a SHA-256 checksum. Inspect the source and screenshots for private data before distribution.
