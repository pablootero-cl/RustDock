use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

const REPO_OWNER: &str = "pablootero-cl";
const REPO_NAME: &str = "RustDock";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/pablootero-cl/RustDock/releases/latest";
const RELEASES_PAGE_URL: &str = "https://github.com/pablootero-cl/RustDock/releases";

#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: String,
    pub notes: String,
    pub html_url: String,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
}

#[derive(Clone, Debug)]
pub enum UpdatePhase {
    Idle,
    Checking,
    UpToDate(String),
    Available(ReleaseInfo),
    Downloading(String),
    AppliedReadyToRestart {
        new_version: String,
        zip_path: PathBuf,
        bin_path: PathBuf,
    },
    DownloadedManual {
        new_version: String,
        zip_path: PathBuf,
        reason: String,
    },
    Error(String),
}

#[derive(Clone)]
pub struct Updater {
    pub auto_check: bool,
    pub state: Arc<Mutex<UpdatePhase>>,
}

impl Updater {
    pub fn new(auto_check: bool) -> Self {
        Self {
            auto_check,
            state: Arc::new(Mutex::new(UpdatePhase::Idle)),
        }
    }

    pub fn phase(&self) -> UpdatePhase {
        self.state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(UpdatePhase::Error("Mutex lock error".to_string()))
    }

    pub fn set_auto_check<F>(&mut self, enabled: bool, on_update: F)
    where
        F: Fn(UpdatePhase) + Send + 'static,
    {
        self.auto_check = enabled;
        if enabled {
            self.check_async(on_update);
        }
    }

    pub fn check_async<F>(&self, on_complete: F)
    where
        F: Fn(UpdatePhase) + Send + 'static,
    {
        if let Ok(mut guard) = self.state.lock() {
            *guard = UpdatePhase::Checking;
        }

        let state_arc = Arc::clone(&self.state);
        let current_ver = env!("CARGO_PKG_VERSION").to_string();

        thread::spawn(move || {
            let result = fetch_latest_release(&current_ver);
            let next_phase = match result {
                Ok(Some(info)) => UpdatePhase::Available(info),
                Ok(None) => UpdatePhase::UpToDate(current_ver),
                Err(err) => UpdatePhase::Error(err),
            };
            if let Ok(mut guard) = state_arc.lock() {
                *guard = next_phase.clone();
            }
            glib::idle_add_once(move || {
                on_complete(next_phase);
            });
        });
    }

    pub fn install_update_async<F>(&self, info: ReleaseInfo, on_complete: F)
    where
        F: Fn(UpdatePhase) + Send + 'static,
    {
        let Some(url) = info.asset_download_url.clone() else {
            open_url_in_browser(&info.html_url);
            let err_phase = UpdatePhase::Error(
                "No se encontró un paquete .zip para este sistema. Se abrió la página de Releases."
                    .to_string(),
            );
            if let Ok(mut guard) = self.state.lock() {
                *guard = err_phase.clone();
            }
            on_complete(err_phase);
            return;
        };

        let asset_name = info
            .asset_name
            .clone()
            .unwrap_or_else(|| format!("RustDock-{}-{}.zip", info.version, platform_tag()));

        if let Ok(mut guard) = self.state.lock() {
            *guard = UpdatePhase::Downloading(asset_name.clone());
        }

        let state_arc = Arc::clone(&self.state);

        thread::spawn(move || {
            let next_phase = download_and_apply_zip(&info.version, &asset_name, &url);
            if let Ok(mut guard) = state_arc.lock() {
                *guard = next_phase.clone();
            }
            glib::idle_add_once(move || {
                on_complete(next_phase);
            });
        });
    }
}

pub fn releases_url() -> &'static str {
    RELEASES_PAGE_URL
}

pub fn repo_slug() -> String {
    format!("{REPO_OWNER}/{REPO_NAME}")
}

fn platform_tag() -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    format!("{os}-{arch}")
}

fn parse_version_parts(v: &str) -> Vec<u64> {
    let cleaned = v.trim().trim_start_matches(['v', 'V']);
    let main_part = cleaned.split(['-', '+']).next().unwrap_or(cleaned);
    main_part
        .split('.')
        .filter_map(|p| p.parse::<u64>().ok())
        .collect()
}

fn is_newer_version(remote: &str, current: &str) -> bool {
    let r_parts = parse_version_parts(remote);
    let c_parts = parse_version_parts(current);
    let max_len = r_parts.len().max(c_parts.len());

    for i in 0..max_len {
        let r = *r_parts.get(i).unwrap_or(&0);
        let c = *c_parts.get(i).unwrap_or(&0);
        if r > c {
            return true;
        }
        if r < c {
            return false;
        }
    }
    false
}

fn select_asset_for_platform(assets: &[serde_json::Value]) -> Option<(String, String)> {
    let os = std::env::consts::OS.to_ascii_lowercase();
    let arch = std::env::consts::ARCH.to_ascii_lowercase();

    let mut best_exact: Option<(String, String)> = None;
    let mut best_os_zip: Option<(String, String)> = None;

    for asset in assets {
        let Some(name) = asset.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(dl_url) = asset.get("browser_download_url").and_then(|v| v.as_str()) else {
            continue;
        };
        let name_l = name.to_ascii_lowercase();
        if !name_l.ends_with(".zip") {
            continue;
        }

        let os_match = if os == "macos" {
            name_l.contains("macos") || name_l.contains("darwin") || name_l.contains("osx")
        } else {
            name_l.contains(&os)
        };

        let arch_match = name_l.contains(&arch)
            || (arch == "x86_64" && (name_l.contains("amd64") || name_l.contains("x64")));

        if os_match && arch_match && best_exact.is_none() {
            best_exact = Some((name.to_string(), dl_url.to_string()));
        } else if os_match && best_os_zip.is_none() {
            best_os_zip = Some((name.to_string(), dl_url.to_string()));
        }
    }

    best_exact.or(best_os_zip)
}

fn build_agent(connect_secs: u64, read_secs: u64) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(connect_secs)))
        .timeout_recv_body(Some(Duration::from_secs(read_secs)))
        .build();
    config.new_agent()
}

fn fetch_latest_release(current_ver: &str) -> Result<Option<ReleaseInfo>, String> {
    let agent = build_agent(5, 8);

    let mut resp = agent
        .get(LATEST_RELEASE_API)
        .header("User-Agent", &format!("RustDock/{current_ver}"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("No se pudo consultar GitHub Releases: {e}"))?;

    let body: serde_json::Value = serde_json::from_reader(resp.body_mut().as_reader())
        .map_err(|e| format!("Respuesta JSON inválida de GitHub: {e}"))?;

    let tag = body
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "El release no incluye tag_name".to_string())?
        .trim()
        .to_string();

    if !is_newer_version(&tag, current_ver) {
        return Ok(None);
    }

    let html_url = body
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(RELEASES_PAGE_URL)
        .to_string();

    let notes = body
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let assets = body
        .get("assets")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let (asset_name, asset_download_url) = match select_asset_for_platform(&assets) {
        Some((n, u)) => (Some(n), Some(u)),
        None => (None, None),
    };

    Ok(Some(ReleaseInfo {
        version: tag,
        notes,
        html_url,
        asset_name,
        asset_download_url,
    }))
}

fn download_target_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let downloads = PathBuf::from(home).join("Downloads");
        if downloads.exists() || fs::create_dir_all(&downloads).is_ok() {
            return downloads;
        }
    }
    std::env::temp_dir()
}

fn find_extracted_binary(extract_dir: &Path) -> Option<PathBuf> {
    let expected_name = if cfg!(target_os = "windows") {
        "rustdock.exe"
    } else {
        "rustdock"
    };

    let mut stack = vec![extract_dir.to_path_buf()];
    let mut fallback_exe: Option<PathBuf> = None;

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.is_file() {
                let fname = path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if fname == expected_name || fname.starts_with("rustdock") {
                    if fname == expected_name {
                        return Some(path);
                    }
                    if fallback_exe.is_none() {
                        fallback_exe = Some(path);
                    }
                }
            }
        }
    }
    fallback_exe
}

fn extract_zip_archive(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    let file = File::open(zip_path).map_err(|e| format!("No se pudo abrir el zip: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("Archivo zip inválido: {e}"))?;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Error leyendo entrada del zip: {e}"))?;
        let Some(enclosed) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest_dir.join(enclosed);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Error creando carpeta en extracción: {e}"))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("Error creando carpeta padre: {e}"))?;
            }
            let mut out_file = File::create(&out_path)
                .map_err(|e| format!("Error creando archivo extraído: {e}"))?;
            io::copy(&mut entry, &mut out_file)
                .map_err(|e| format!("Error escribiendo archivo extraído: {e}"))?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn set_executable_permission(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(perms.mode() | 0o755);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn set_executable_permission(_path: &Path) {}

fn replace_current_executable(new_bin_src: &Path, zip_path: &Path, version: &str) -> UpdatePhase {
    let current_exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            return UpdatePhase::DownloadedManual {
                new_version: version.to_string(),
                zip_path: zip_path.to_path_buf(),
                reason: format!("No se pudo ubicar el ejecutable actual: {e}"),
            };
        }
    };

    let backup_path = if cfg!(target_os = "windows") {
        current_exe.with_extension("old.exe")
    } else {
        PathBuf::from(format!("{}.old", current_exe.to_string_lossy()))
    };

    let _ = fs::remove_file(&backup_path);

    if current_exe.exists()
        && let Err(e) = fs::rename(&current_exe, &backup_path)
    {
        return UpdatePhase::DownloadedManual {
            new_version: version.to_string(),
            zip_path: zip_path.to_path_buf(),
            reason: format!("No se pudo mover el binario anterior para reemplazarlo: {e}"),
        };
    }

    if let Err(e) = fs::copy(new_bin_src, &current_exe) {
        let _ = fs::rename(&backup_path, &current_exe);
        return UpdatePhase::DownloadedManual {
            new_version: version.to_string(),
            zip_path: zip_path.to_path_buf(),
            reason: format!("No se pudo copiar la nueva versión: {e}"),
        };
    }

    set_executable_permission(&current_exe);

    #[cfg(not(target_os = "windows"))]
    let _ = fs::remove_file(&backup_path);

    UpdatePhase::AppliedReadyToRestart {
        new_version: version.to_string(),
        zip_path: zip_path.to_path_buf(),
        bin_path: current_exe,
    }
}

fn download_and_apply_zip(version: &str, asset_name: &str, url: &str) -> UpdatePhase {
    let out_dir = download_target_dir();
    let zip_path = out_dir.join(asset_name);

    let agent = build_agent(8, 60);

    let mut resp = match agent
        .get(url)
        .header(
            "User-Agent",
            &format!("RustDock/{}", env!("CARGO_PKG_VERSION")),
        )
        .call()
    {
        Ok(r) => r,
        Err(e) => {
            return UpdatePhase::Error(format!("Error al descargar actualización: {e}"));
        }
    };

    let reader = resp.body_mut().as_reader();
    let mut buf = Vec::new();
    if let Err(e) = reader.take(512 * 1024 * 1024).read_to_end(&mut buf) {
        return UpdatePhase::Error(format!("Error leyendo el paquete descargado: {e}"));
    }

    if let Ok(mut out_file) = File::create(&zip_path) {
        if let Err(e) = out_file.write_all(&buf) {
            return UpdatePhase::Error(format!("Error guardando el archivo .zip: {e}"));
        }
    } else {
        return UpdatePhase::Error(format!(
            "No se pudo escribir el archivo en {}",
            zip_path.display()
        ));
    }

    let extract_dir = std::env::temp_dir().join(format!("rustdock_update_{}", std::process::id()));
    let _ = fs::remove_dir_all(&extract_dir);
    if let Err(e) = extract_zip_archive(&zip_path, &extract_dir) {
        return UpdatePhase::DownloadedManual {
            new_version: version.to_string(),
            zip_path,
            reason: e,
        };
    }

    let Some(new_bin) = find_extracted_binary(&extract_dir) else {
        let _ = fs::remove_dir_all(&extract_dir);
        return UpdatePhase::DownloadedManual {
            new_version: version.to_string(),
            zip_path,
            reason: "No se encontró el ejecutable de RustDock dentro del .zip".to_string(),
        };
    };

    let result = replace_current_executable(&new_bin, &zip_path, version);
    let _ = fs::remove_dir_all(&extract_dir);
    result
}

pub fn open_folder_for_path(path: &Path) {
    let target = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| path.to_path_buf())
    };

    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open")
        .arg(&target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("explorer");
        cmd.arg(&target).creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
    }

    #[cfg(target_os = "macos")]
    let _ = Command::new("open")
        .arg(&target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
    }

    #[cfg(target_os = "macos")]
    let _ = Command::new("open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn restart_application(bin_path: &Path) {
    let mut cmd = Command::new(bin_path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let _ = cmd.spawn();
    gtk::main_quit();
}
