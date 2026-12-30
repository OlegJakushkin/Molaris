use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Launch {
    pub input: Option<PathBuf>,
    pub demo: bool,
    pub tooth: Option<u8>,
    pub mesh: bool,
    pub guide: bool,
    pub site: Option<u8>,
    pub contrast: Option<u8>,
    pub region: bool,
    pub sketch: bool,
    pub detail: bool,
    pub snapshot: Option<PathBuf>,
    pub close_after_snapshot: bool,
    pub compat: bool,
    pub size: Option<[f32; 2]>,
    pub view: String,
}
fn nearby() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let cwd = std::env::current_dir().ok();
    for folder in [exe.as_deref().and_then(Path::parent), cwd.as_deref()].into_iter().flatten() {
        let data = folder.join("Data");
        if data.is_dir() {
            return Some(data);
        }
        if folder.file_name().is_some_and(|x| x.eq_ignore_ascii_case("Molaris"))
            && let Some(parent) = folder.parent()
            && parent.join("Data").is_dir()
        {
            return Some(parent.join("Data"));
        }
    }
    None
}
impl Launch {
    pub fn from_env() -> Self {
        let mut o = Self::default();
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--demo") => o.demo = true,
                Some("--compat") => o.compat = true,
                Some("--guide") => o.guide = true,
                Some("--site") => o.site = args.next().and_then(|n| n.to_str()?.parse().ok()),
                Some("--contrast") => o.contrast = Some(args.next().and_then(|n| n.to_str()?.parse().ok()).unwrap_or(0)),
                Some("--region") => o.region = true,
                Some("--sketch") => o.sketch = true,
                Some("--sr4") => o.detail = true,
                Some("--tooth" | "--mesh") => {
                    o.mesh = arg == "--mesh";
                    o.tooth = args.next().and_then(|x| if x == "all" { Some(0) } else { x.to_str()?.parse().ok() });
                    o.view = "teeth".into();
                }
                Some("--snapshot") => o.snapshot = args.next().map(PathBuf::from),
                Some("--close-after-snapshot") => o.close_after_snapshot = true,
                Some("--view") => o.view = args.next().unwrap_or_default().to_string_lossy().to_lowercase(),
                Some("--size") => {
                    if let Some(size) = args.next()
                        && let Some((x, y)) = size.to_string_lossy().split_once('x')
                        && let (Ok(w), Ok(h)) = (x.parse::<u32>(), y.parse::<u32>())
                    {
                        o.size = Some([w.clamp(960, 4096) as f32, h.clamp(640, 2600) as f32]);
                    }
                }
                _ => o.input = Some(PathBuf::from(arg)),
            }
        }
        if o.input.is_none() && !o.demo {
            o.input = nearby();
        }
        o
    }
}
