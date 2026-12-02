mod input;
mod model;
mod renderer;
mod scanner;
mod pe;
mod bcpack;
pub mod ttpf;
pub mod rds5;
mod etpf;
mod gfx10_tile;
mod texture;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use input::{ControllerInput, InputAction, handle_window_event};
use model::{MeshData, Vertex, load_model};
use renderer::Renderer;
use texture::TextureStore;
use scanner::{
    IdentifiedFile, export_ttpf_report, is_preview_image, is_supported_model, is_ttpf_file,
    load_preview_image, scan_directory,
};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const DUMP_DIR: &str = ".";
const MAX_IMAGE_ASSETS: usize = 128;
const MAX_MODEL_ASSETS: usize = 512;
const MAX_TTPF_ASSETS: usize = 256;
/// Default wgpu limit for a 2D texture side; larger decoded textures are halved to fit.
const MAX_TEXTURE_SIDE: u32 = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssetKind {
    Model,
    Image,
    Ttpf,
}

#[derive(Clone, Debug)]
struct AssetEntry {
    path: PathBuf,
    kind: AssetKind,
    diagnostic: Option<String>,
}

struct CommandLine {
    dump_dir: PathBuf,
    model_path: Option<PathBuf>,
    ttpf_out_dir: Option<PathBuf>,
    /// Open this one `.ttpf` directly instead of scanning a folder.
    ttpf_file: Option<PathBuf>,
    /// Record to show first inside the `.ttpf`.
    start_record: Option<usize>,
}

fn parse_command_line() -> Result<CommandLine, String> {
    let mut dump_dir = std::env::var_os("XBOX_DUMP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DUMP_DIR));
    let mut model_path = None;
    let mut ttpf_out_dir = std::env::var_os("TTPF_EXPORT_DIR").map(PathBuf::from);
    let mut ttpf_file = None;
    let mut start_record = None;
    let mut args = std::env::args_os().skip(1);

    while let Some(arg) = args.next() {
        match arg.to_string_lossy().as_ref() {
            "--dump" => {
                dump_dir = args
                    .next()
                    .map(PathBuf::from)
                    .ok_or_else(|| "--dump requires a folder path".to_owned())?;
            }
            "--model" => {
                model_path = Some(
                    args.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| "--model requires a model path".to_owned())?,
                );
            }
            "--ttpf-out" => {
                ttpf_out_dir = Some(
                    args.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| "--ttpf-out requires a folder path".to_owned())?,
                );
            }
            "--ttpf" => {
                ttpf_file = Some(
                    args.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| "--ttpf requires a .ttpf file path".to_owned())?,
                );
            }
            "--record" => {
                start_record = Some(
                    args.next()
                        .and_then(|v| v.to_string_lossy().parse().ok())
                        .ok_or_else(|| "--record requires a record number".to_owned())?,
                );
            }
            "--help" | "-h" => {
                return Err(
                    "Usage: xbox_dump_viewer --dump <folder | file.ttpf> [--model <file.glb|file.gltf|file.obj>] [--ttpf-out <report_dir>]\n       xbox_dump_viewer --ttpf <file.ttpf> [--record <n>]"
                        .to_owned(),
                );
            }
            _ if model_path.is_none() => model_path = Some(PathBuf::from(arg)),
            _ => return Err(format!("unrecognized argument: {}", arg.to_string_lossy())),
        }
    }

    // A .ttpf given as the dump "folder" (e.g. run_viewer.bat file.ttpf) is opened directly.
    if ttpf_file.is_none() && dump_dir.is_file() && scanner::is_ttpf_file(&dump_dir) {
        ttpf_file = Some(dump_dir.clone());
    }

    Ok(CommandLine {
        dump_dir,
        model_path,
        ttpf_out_dir,
        ttpf_file,
        start_record,
    })
}

fn build_asset_catalog(files: &[IdentifiedFile], explicit_model: Option<&Path>) -> Vec<AssetEntry> {
    let mut models = files
        .iter()
        .filter(|file| is_supported_model(&file.path))
        .take(MAX_MODEL_ASSETS)
        .map(|file| AssetEntry {
            path: file.path.clone(),
            kind: AssetKind::Model,
            diagnostic: None,
        })
        .collect::<Vec<_>>();

    let mut images = files
        .iter()
        .filter(|file| is_preview_image(&file.path))
        .take(MAX_IMAGE_ASSETS)
        .map(|file| AssetEntry {
            path: file.path.clone(),
            kind: AssetKind::Image,
            diagnostic: None,
        })
        .collect::<Vec<_>>();

    let mut ttpf_entries = files
        .iter()
        .filter(|file| is_ttpf_file(&file.path))
        .take(MAX_TTPF_ASSETS)
        .map(|file| AssetEntry {
            path: file.path.clone(),
            kind: AssetKind::Ttpf,
            diagnostic: file
                .ttpf_inspection
                .as_ref()
                .map(|i| i.diagnostic.clone())
                .or_else(|| Some(file.status.clone())),
        })
        .collect::<Vec<_>>();

    if let Some(path) = explicit_model.filter(|path| is_supported_model(path)) {
        if !models.iter().any(|entry| entry.path == path) {
            models.insert(
                0,
                AssetEntry {
                    path: path.to_path_buf(),
                    kind: AssetKind::Model,
                    diagnostic: None,
                },
            );
        }
    }

    models.sort_by(|a, b| a.path.cmp(&b.path));
    images.sort_by(|a, b| a.path.cmp(&b.path));
    ttpf_entries.sort_by(|a, b| a.path.cmp(&b.path));

    // Models first, then raster images, then inspected TTPF containers.
    models.extend(images);
    models.extend(ttpf_entries);
    models
}

struct App {
    assets: Vec<AssetEntry>,
    current_idx: usize,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    controller: ControllerInput,
    load_error: Option<String>,
    mouse_dragging: bool,
    last_cursor: Option<(f64, f64)>,
    /// The `.ttpf` store of the selected asset, kept open while it stays selected.
    store: Option<OpenStore>,
    start_record: Option<usize>,
}

struct OpenStore {
    path: PathBuf,
    store: TextureStore,
    /// Records that can be shown, and the position in that list.
    viewable: Vec<usize>,
    pos: usize,
}

impl OpenStore {
    fn describe(&self) -> String {
        if self.viewable.is_empty() {
            return format!("no viewable textures of {}", self.store.records.len());
        }
        let rec = &self.store.records[self.viewable[self.pos]];
        let mut s = format!("texture {}/{} — {}", self.pos + 1, self.viewable.len(), rec.summary());
        if let Ok(plan) = &rec.plan {
            if let Some(note) = plan.layout.note {
                s += &format!(" — {note}");
            }
        }
        s
    }
}

/// A flat, double-sided quad with the image's aspect ratio, facing +Z.
fn image_quad(width: u32, height: u32) -> Result<MeshData, String> {
    let aspect = width.max(1) as f32 / height.max(1) as f32;
    let (x, y) = if aspect >= 1.0 { (1.0, 1.0 / aspect) } else { (aspect, 1.0) };
    let vertices = vec![
        Vertex { position: [-x, -y, 0.0], uv: [0.0, 1.0] },
        Vertex { position: [x, -y, 0.0], uv: [1.0, 1.0] },
        Vertex { position: [x, y, 0.0], uv: [1.0, 0.0] },
        Vertex { position: [-x, y, 0.0], uv: [0.0, 0.0] },
    ];
    MeshData::from_decoded(vertices, vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2], None)
}

impl App {
    fn current_asset(&self) -> Option<&AssetEntry> {
        self.assets.get(self.current_idx)
    }

    fn sync_title(&self) {
        let Some(window) = &self.window else {
            return;
        };
        let title = match (self.current_asset(), &self.load_error) {
            (Some(asset), Some(error)) => format!(
                "Xbox Dump Asset Viewer — {} [{}/{}] — {}",
                asset
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("asset"),
                self.current_idx + 1,
                self.assets.len(),
                error
            ),
            (Some(asset), None) => format!(
                "Xbox Dump Asset Viewer — {} ({}) [{}/{}]",
                asset
                    .path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("asset"),
                match asset.kind {
                    AssetKind::Model => "3D model",
                    AssetKind::Image => "image",
                    AssetKind::Ttpf => "TTPF texture store",
                },
                self.current_idx + 1,
                self.assets.len()
            ),
            (None, _) => "Xbox Dump Asset Viewer — no supported preview assets found".to_owned(),
        };
        let title = match (&self.store, self.current_asset()) {
            (Some(open), Some(asset)) if asset.kind == AssetKind::Ttpf && open.path == asset.path => {
                format!("{title} — {}", open.describe())
            }
            _ => title,
        };
        window.set_title(&title);
    }

    fn display_current_asset(&mut self) {
        let Some(asset) = self.current_asset().cloned() else {
            self.load_error = None;
            self.sync_title();
            return;
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };

        self.load_error = match asset.kind {
            AssetKind::Image => {
                renderer.reset_mesh();
                match load_preview_image(&asset.path) {
                    Ok(image) => {
                        renderer.set_image(Some(&image));
                        None
                    }
                    Err(error) => {
                        renderer.set_image(None);
                        Some(error)
                    }
                }
            }
            AssetKind::Model => match load_model(&asset.path) {
                Ok(mesh) => match renderer.set_mesh(&mesh) {
                    Ok(()) => {
                        renderer.set_image(mesh.texture.as_ref());
                        renderer.yaw = 0.6;
                        renderer.pitch = 0.35;
                        renderer.distance = 3.2;
                        println!(
                            "Rendered model {} ({} vertices, {} indices)",
                            asset.path.display(),
                            mesh.vertices.len(),
                            mesh.indices.len()
                        );
                        None
                    }
                    Err(error) => {
                        renderer.reset_mesh();
                        renderer.set_image(None);
                        Some(error)
                    }
                },
                Err(error) => {
                    renderer.reset_mesh();
                    renderer.set_image(None);
                    Some(error)
                }
            },
            AssetKind::Ttpf => {
                self.show_ttpf_texture(&asset);
                return;
            }
        };

        self.sync_title();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Opens the selected `.ttpf` (once) and shows its current texture.
    fn show_ttpf_texture(&mut self, asset: &AssetEntry) {
        if self.store.as_ref().map(|s| s.path != asset.path).unwrap_or(true) {
            self.store = None;
            println!("Opening texture store {} ...", asset.path.display());
            match TextureStore::open(&asset.path) {
                Ok(store) => {
                    let viewable = store.viewable();
                    println!(
                        "  ETPF version {}, {} records, {} viewable",
                        store.version,
                        store.records.len(),
                        viewable.len()
                    );
                    let mut reasons = std::collections::BTreeMap::<String, usize>::new();
                    for rec in &store.records {
                        if let Err(reason) = &rec.plan {
                            *reasons.entry(reason.clone()).or_default() += 1;
                        }
                    }
                    for (reason, count) in reasons {
                        println!("  not viewable: {count:5} {reason}");
                    }
                    let pos = self
                        .start_record
                        .take()
                        .and_then(|r| viewable.iter().position(|&i| i >= r))
                        .unwrap_or(0);
                    self.store = Some(OpenStore { path: asset.path.clone(), store, viewable, pos });
                }
                Err(error) => {
                    let diag = asset.diagnostic.clone().unwrap_or_default();
                    if let Some(renderer) = self.renderer.as_mut() {
                        renderer.set_ttpf_fallback(&error);
                    }
                    println!("TTPF {} could not be opened: {error} | {diag}", asset.path.display());
                    self.load_error = Some(format!("cannot open texture store: {error}"));
                    self.finish_display();
                    return;
                }
            }
        }

        let open = self.store.as_ref().expect("store opened above");
        let decoded = match open.viewable.get(open.pos) {
            Some(&record) => {
                let started = Instant::now();
                let result = open.store.decode(record);
                if let Ok(image) = &result {
                    println!("  {} decoded in {:.0?}", image.name, started.elapsed());
                }
                result
            }
            None => Err("this store has no textures this build can show".to_owned()),
        };
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        self.load_error = match decoded.and_then(|image| {
            let image = texture::fit_to(image, MAX_TEXTURE_SIDE);
            renderer.set_mesh(&image_quad(image.width, image.height)?)?;
            renderer.set_image(Some(&image));
            Ok(())
        }) {
            Ok(()) => {
                renderer.yaw = 0.0;
                renderer.pitch = 0.0;
                renderer.distance = 2.6;
                None
            }
            Err(error) => {
                renderer.set_ttpf_fallback(&error);
                eprintln!("  texture failed: {error}");
                Some(error)
            }
        };
        self.finish_display();
    }

    fn finish_display(&mut self) {
        self.sync_title();
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Moves through the textures of the open `.ttpf`, wrapping at both ends.
    fn step_texture(&mut self, step: i32) {
        let Some(asset) = self.current_asset().cloned() else {
            return;
        };
        if asset.kind != AssetKind::Ttpf {
            return;
        }
        let Some(open) = self.store.as_mut() else {
            return;
        };
        let n = open.viewable.len() as i64;
        if n == 0 {
            return;
        }
        open.pos = (open.pos as i64 + i64::from(step)).rem_euclid(n) as usize;
        self.show_ttpf_texture(&asset);
    }

    fn select_asset(&mut self, next: bool) {
        if self.assets.is_empty() {
            return;
        }
        self.current_idx = if next {
            (self.current_idx + 1) % self.assets.len()
        } else {
            (self.current_idx + self.assets.len() - 1) % self.assets.len()
        };
        self.display_current_asset();
    }

    fn apply_action(&mut self, action: InputAction, event_loop: &ActiveEventLoop) {
        match action {
            InputAction::NextImage => self.select_asset(true),
            InputAction::PrevImage => self.select_asset(false),
            InputAction::StepTexture(step) => self.step_texture(step),
            InputAction::Resize(width, height) => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(width, height);
                }
            }
            InputAction::Redraw => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.render();
                }
            }
            InputAction::Close => event_loop.exit(),
            InputAction::None => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
        let attrs = Window::default_attributes()
            .with_title("Xbox Dump Asset Viewer")
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 800));
        let window = Arc::new(event_loop.create_window(attrs).expect("create window failed"));
        let renderer = pollster::block_on(Renderer::new(window.clone(), None));
        self.window = Some(window.clone());
        self.renderer = Some(renderer);
        self.display_current_asset();
        self.sync_title();
        window.request_redraw();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let cam = self.controller.poll_camera(0.016);
        if cam.yaw_delta != 0.0 || cam.pitch_delta != 0.0 || cam.zoom_delta != 0.0 {
            if let Some(renderer) = self.renderer.as_mut() {
                renderer.yaw += cam.yaw_delta;
                renderer.pitch = (renderer.pitch + cam.pitch_delta).clamp(-1.3, 1.3);
                renderer.distance = (renderer.distance + cam.zoom_delta).clamp(1.5, 30.0);
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        loop {
            let action = self.controller.poll_action();
            if matches!(action, InputAction::None) {
                break;
            }
            self.apply_action(action, event_loop);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match &event {
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.mouse_dragging = *state == ElementState::Pressed;
                if !self.mouse_dragging {
                    self.last_cursor = None;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let current = (position.x, position.y);
                if self.mouse_dragging {
                    if let Some(previous) = self.last_cursor {
                        let dx = (current.0 - previous.0) as f32;
                        let dy = (current.1 - previous.1) as f32;
                        if let Some(renderer) = self.renderer.as_mut() {
                            renderer.yaw += dx * 0.008;
                            renderer.pitch = (renderer.pitch + dy * 0.008).clamp(-1.3, 1.3);
                        }
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                    }
                }
                self.last_cursor = Some(current);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y,
                    MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) / 40.0,
                };
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.distance = (renderer.distance - amount * 0.35).clamp(1.5, 30.0);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            _ => {}
        }
        self.apply_action(handle_window_event(&event), event_loop);
    }
}

fn main() {
    let command_line = parse_command_line().unwrap_or_else(|message| {
        eprintln!("{message}");
        std::process::exit(2);
    });

    if let Some(path) = command_line.ttpf_file.clone() {
        if !path.is_file() {
            eprintln!("Texture store not found: {}", path.display());
            std::process::exit(2);
        }
        let assets = vec![AssetEntry { path, kind: AssetKind::Ttpf, diagnostic: None }];
        run_viewer(assets, 0, command_line.start_record);
        return;
    }

    println!("Scanning dump folder: {}", command_line.dump_dir.display());
    let files = scan_directory(&command_line.dump_dir);
    let total_bytes: u64 = files.iter().map(|file| file.size).sum();
    let files_with_headers = files.iter().filter(|file| !file.magic_hex.is_empty()).count();
    let problem_files = files
        .iter()
        .filter(|file| file.status.starts_with("WARN") || file.status.starts_with("ERROR"))
        .count();
    let assets = build_asset_catalog(&files, command_line.model_path.as_deref());
    let model_count = assets.iter().filter(|asset| asset.kind == AssetKind::Model).count();
    let image_count = assets
        .iter()
        .filter(|asset| asset.kind == AssetKind::Image)
        .count();
    let ttpf_count = assets
        .iter()
        .filter(|asset| asset.kind == AssetKind::Ttpf)
        .count();
    let proprietary_count = files
        .iter()
        .filter(|file| {
            matches!(
                file.path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "rpf"
                    | "ytd"
                    | "ydr"
                    | "ydd"
                    | "yft"
                    | "ybn"
                    | "ymap"
                    | "ytyp"
                    | "ycd"
                    | "awc"
                    | "ttpf"
                    | "xvd"
                    | "dds"
            )
        })
        .count();

    println!(
        "Scanned {} files ({} bytes; {} with headers; {} warnings/errors). Catalog: {} models, {} images, {} TTPF files ({} proprietary/container assets total).",
        files.len(),
        total_bytes,
        files_with_headers,
        problem_files,
        model_count,
        image_count,
        ttpf_count,
        proprietary_count
    );

    for file in files.iter().filter(|file| file.ttpf_inspection.is_some()) {
        let insp = file.ttpf_inspection.as_ref().expect("filtered to ttpf_inspection");
        println!("TTPF: {} | {}", file.path.display(), insp.diagnostic);
        if let Some(out_dir) = &command_line.ttpf_out_dir {
            match export_ttpf_report(&file.path, out_dir) {
                Ok(report) => println!("  Exported TTPF report: {}", report.display()),
                Err(err) => eprintln!("  TTPF export warning ({}): {err}", file.path.display()),
            }
        }
    }

    for file in files.iter().filter(|file| file.pe_analysis.is_some()) {
        let analysis = file.pe_analysis.as_ref().expect("filtered to PE analysis");
        let graphics = if analysis.graphics_apis.is_empty() {
            "no recognized graphics API imports".to_owned()
        } else {
            analysis.graphics_apis.join(", ")
        };
        let sections = analysis
            .sections
            .iter()
            .map(|section| {
                format!(
                    "{}@{:08X} (virtual {} bytes, raw {} bytes)",
                    section.name, section.virtual_address, section.virtual_size, section.raw_size
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "PE: {} | {} | entry RVA 0x{:08X} | image base 0x{:X} | {} imports | rendering: {} | sections: {}",
            file.path.display(),
            analysis.architecture,
            analysis.entry_point_rva,
            analysis.image_base,
            analysis.imports.len(),
            graphics,
            sections
        );
        for import in analysis.imports.iter().take(32) {
            println!("  {}!{}", import.library, import.symbol);
        }
        if analysis.imports.len() > 32 {
            println!("  … {} additional imports", analysis.imports.len() - 32);
        }
    }

    let current_idx = command_line
        .model_path
        .as_ref()
        .and_then(|path| assets.iter().position(|asset| asset.path == *path))
        .unwrap_or(0);

    run_viewer(assets, current_idx, command_line.start_record);
}

fn run_viewer(assets: Vec<AssetEntry>, current_idx: usize, start_record: Option<usize>) {
    let event_loop = EventLoop::new().expect("event loop failed");
    let mut app = App {
        assets,
        current_idx,
        window: None,
        renderer: None,
        controller: ControllerInput::new(),
        load_error: None,
        mouse_dragging: false,
        last_cursor: None,
        store: None,
        start_record,
    };
    event_loop.run_app(&mut app).expect("run_app failed");
}
