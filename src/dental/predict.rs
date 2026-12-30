//! IPC for the optional Torch worker. Only voxel values go through the pipes.
//! The small compressed cache contains derived labels, no names or DICOM headers.
use crate::{scan::Progress, volume::Volume};
use anyhow::{Context, Result, bail, ensure};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use glam::{IVec3, UVec3, Vec3};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::Ordering,
    thread,
    time::Duration,
};

const MAGIC: &[u8; 8] = b"AVPRED01";
const WORKER: &str = if cfg!(target_os = "windows") { "molaris-infer.exe" } else { "molaris-infer" };

#[derive(Debug, Clone, Copy)]
pub struct Crop {
    pub start: IVec3,
    pub size: UVec3,
}
impl Crop {
    pub fn for_volume(v: &Volume) -> Result<Self> {
        let g = v.grid;
        ensure!(cfg!(target_endian = "little"), "The local model expects a little-endian computer.");
        ensure!(
            v.modality.trim() == "CT" && g.spacing.min_element() >= 0.12 && g.spacing.max_element() <= 0.65,
            "Tooth recognition requires a CT stack with 0.12–0.65 mm spacing."
        );
        let size = (Vec3::new(115.2, 115.2, 96.) / g.spacing).round().as_uvec3();
        ensure!(size.as_u64vec3().element_product() <= 160_000_000, "The native tooth region is too large to analyze on this computer.");
        let mid = v.initial.as_ivec3() + IVec3::new(0, (10. / g.spacing.y).round() as i32, 0);
        Ok(Self { start: mid - size.as_ivec3() / 2, size })
    }
    fn len(self) -> usize {
        self.size.element_product() as usize
    }
    /// Pairs of scan and corresponding ROI row offsets, clipped against the real scan.
    fn rows(self, v: &Volume, mut visit: impl FnMut(usize, usize, usize)) {
        let g = v.grid;
        let begin = self.start.max(IVec3::ZERO).as_uvec3();
        let end = (self.start + self.size.as_ivec3()).min(g.size.as_ivec3()).max(IVec3::ZERO).as_uvec3();
        if !begin.cmplt(end).all() {
            return;
        }
        for z in begin.z..end.z {
            for y in begin.y..end.y {
                let p = UVec3::new(begin.x, y, z);
                let q = (p.as_ivec3() - self.start).as_uvec3();
                let offset = ((q.z * self.size.y + q.y) * self.size.x + q.x) as usize;
                visit(g.index(p), offset, (end.x - begin.x) as usize);
            }
        }
    }
    fn input(self, v: &Volume, mut writer: impl Write) -> Result<()> {
        let mut ct = vec![-1000i16; self.len()];
        self.rows(v, |i, j, n| ct[j..j + n].copy_from_slice(&v.voxels[i..i + n]));
        writer.write_all(b"AVT1")?;
        for n in [self.size.z, self.size.y, self.size.x] {
            writer.write_all(&n.to_le_bytes())?;
        }
        writer.write_all(bytemuck::cast_slice(&ct))?;
        Ok(())
    }
    fn expand(self, v: &Volume, local: &[u8]) -> Vec<u8> {
        let mut global = vec![0u8; v.grid.len_voxels()];
        self.rows(v, |i, j, n| global[i..i + n].copy_from_slice(&local[j..j + n]));
        global
    }
    fn key(self, v: &Volume) -> Result<[u8; 32]> {
        let mut h = Sha256::new();
        h.update(MAGIC);
        h.update(v.identity.as_bytes());
        h.update(serde_json::to_vec(&(v.grid, self.start, self.size))?);
        h.update(bytemuck::cast_slice(&v.voxels));
        Ok(h.finalize().into())
    }
}

/// Locate only the installed sibling directory or the Cargo package during development.
/// Never run a program chosen from the opened scan directory or a file picker.
pub fn root() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let bin = exe.parent().context("Missing app folder")?;
    if let Some(target) = bin.ancestors().take(4).find(|a| a.file_name().is_some_and(|n| n == "target"))
        && let Some(package) = target.parent()
        && package.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Molaris"))
        && package.join("Cargo.toml").is_file()
    {
        return Ok(package.into());
    }
    Ok(bin.join("Molaris"))
}

fn torch_lib() -> Option<PathBuf> {
    let from_env = std::env::var_os("LIBTORCH").map(|s| PathBuf::from(s).join("lib"));
    let local = std::env::var_os("APPDATA").map(|s| PathBuf::from(s).join("Python/Python313/site-packages/torch/lib"));
    [from_env, local].into_iter().flatten().find(|p| p.is_absolute() && p.join("torch_cpu.dll").is_file())
}

fn run(v: &Volume, crop: Crop, runtime: &Path, progress: &Progress) -> Result<Vec<u8>> {
    let exe = runtime.join(WORKER);
    ensure!(
        exe.is_file() && runtime.join("universal.pt").is_file() && runtime.join("universal.sha256").is_file(),
        "The optional tooth model or its worker is missing. See the local build instructions."
    );
    let mut cmd = Command::new(exe);
    cmd.current_dir(runtime).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        if let Some(lib) = torch_lib() {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let entries = std::iter::once(lib).chain(std::env::split_paths(&path));
            cmd.env("PATH", std::env::join_paths(entries)?);
        }
    }
    let mut child = cmd.spawn().context("Could not start the local neural worker")?;
    let input = child.stdin.take().context("Input pipe unavailable")?;
    let mut output = child.stdout.take().context("Output pipe unavailable")?;
    let updates = child.stderr.take().context("Progress pipe unavailable")?;
    let data = thread::scope(|scope| -> Result<Vec<u8>> {
        let send = scope.spawn(move || crop.input(v, input));
        let logs = scope.spawn(move || {
            let mut msg = String::new();
            for line in BufReader::new(updates).lines().map_while(Result::ok) {
                if let Some(n) = line.strip_prefix("progress ").and_then(|x| x.parse::<usize>().ok()) {
                    progress.count.store(n.min(90), Ordering::Relaxed);
                } else if msg.len() < 1600 {
                    msg.push_str(&line);
                    msg.push(' ');
                }
            }
            msg
        });
        let read = scope.spawn(move || -> Result<Vec<u8>> {
            let mut magic = [0; 4];
            output.read_exact(&mut magic)?;
            ensure!(&magic == b"AVM1", "Incompatible tooth worker");
            let mut labels = vec![0u8; crop.len()];
            output.read_exact(&mut labels)?;
            Ok(labels)
        });
        let status = loop {
            if progress.cancelled.load(Ordering::Relaxed) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Cancelled")
            }
            if let Some(s) = child.try_wait()? {
                break s;
            }
            thread::sleep(Duration::from_millis(80));
        };
        let msg = logs.join().unwrap_or_default();
        ensure!(status.success(), "Tooth inference stopped ({status}). Check the Torch runtime and available memory. {msg}");
        send.join().map_err(|_| anyhow::anyhow!("Failed to send the volume"))??;
        read.join().map_err(|_| anyhow::anyhow!("Failed to receive tooth labels"))?
    })?;
    ensure!(data.iter().all(|&l| l <= 55), "The neural worker returned invalid classes");
    Ok(data)
}

pub fn cache_path(v: &Volume) -> Result<PathBuf> {
    let filename = crate::digest_hex(&Sha256::digest(v.identity.as_bytes()));
    Ok(root()?.join("cache").join(format!("{}.avm.gz", &filename[..24])))
}

fn save(path: &Path, key: &[u8; 32], data: &[u8]) -> Result<()> {
    let dir = path.parent().context("Cache folder unavailable")?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    {
        let mut gz = GzEncoder::new(tmp.as_file_mut(), Compression::fast());
        gz.write_all(MAGIC)?;
        gz.write_all(key)?;
        gz.write_all(data)?;
        gz.finish()?;
    }
    tmp.persist(path)?;
    Ok(())
}
fn read(path: &Path, key: &[u8; 32], len: usize) -> Result<Vec<u8>> {
    let mut gz = GzDecoder::new(BufReader::new(File::open(path)?));
    let mut header = [0; 40];
    gz.read_exact(&mut header)?;
    ensure!(&header[..8] == MAGIC && &header[8..] == key, "The saved review is for a different scan or version. Run the analysis again.");
    let mut buffer = vec![0u8; len];
    gz.read_exact(&mut buffer)?;
    ensure!(gz.read(&mut [0])? == 0 && buffer.iter().all(|&id| id <= 55), "Invalid saved tooth data. Run the analysis again.");
    Ok(buffer)
}

pub struct Prediction {
    pub labels: Vec<u8>,
    pub cached: bool,
    pub region: Crop,
}
pub fn predict(v: &Volume, computed: bool, progress: &Progress) -> Result<Prediction> {
    progress.stage(100);
    let crop = Crop::for_volume(v)?;
    let path = cache_path(v)?;
    let key = crop.key(v)?;
    progress.check()?;
    let (labels, cached) = if computed {
        let labels = run(v, crop, &root()?.join("runtime"), progress)?;
        progress.check()?;
        let cached = save(&path, &key, &labels).is_ok();
        (labels, cached)
    } else {
        (read(&path, &key, crop.len()).context("Could not read the saved tooth data")?, true)
    };
    progress.count.store(91, Ordering::Relaxed);
    Ok(Prediction { labels: crop.expand(v, &labels), cached, region: crop })
}
