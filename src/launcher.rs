use crate::config::DockItem;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn open_path_with_default(path: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd")
            .args(["/C", "start", "", path])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("xdg-open")
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = path;
    }
}

pub fn launch_item(item: &DockItem) -> Result<(), String> {
    if item.item_type == "folder" {
        open_path_with_default(&item.path);
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        if item.path.trim().is_empty() {
            return Err("Comando vacío".to_string());
        }
        let mut cmd = if item.terminal {
            let mut c = Command::new("cmd");
            c.args(["/C", "start", "cmd", "/K", &item.path]);
            c
        } else {
            let mut c = Command::new("cmd");
            c.args(["/C", "start", "", &item.path]);
            c
        };

        if !item.working_dir.is_empty() && Path::new(&item.working_dir).is_dir() {
            cmd.current_dir(&item.working_dir);
        }

        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("No se pudo ejecutar '{}': {e}", item.path))?;

        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        let cleaned_cmd: String = item
            .path
            .split_whitespace()
            .filter(|tok| !matches!(*tok, "%u" | "%U" | "%f" | "%F" | "%i" | "%c" | "%k"))
            .collect::<Vec<_>>()
            .join(" ");

        let parts = shell_words::split(&cleaned_cmd)
            .map_err(|e| format!("Error al interpretar comando: {e}"))?;

        let (program, args) = parts
            .split_first()
            .ok_or_else(|| "Comando vacío".to_string())?;

        let mut cmd = if item.terminal {
            let mut c = Command::new("x-terminal-emulator");
            c.arg("-e").arg(program).args(args);
            c
        } else {
            let mut c = Command::new(program);
            c.args(args);
            c
        };

        if !item.working_dir.is_empty() && Path::new(&item.working_dir).is_dir() {
            cmd.current_dir(&item.working_dir);
        }

        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("No se pudo ejecutar '{program}': {e}"))?;

        Ok(())
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = item;
        Err("Sistema operativo no soportado".to_string())
    }
}

/// Busca un archivo de icono si el lanzador trae ruta absoluta, relativa o en directorios conocidos
pub fn resolve_icon_file(raw_icon: &str, working_dir: &str) -> Option<PathBuf> {
    let trimmed = raw_icon.trim();
    if trimmed.is_empty() {
        return None;
    }

    let p = Path::new(trimmed);
    if p.is_absolute() && p.is_file() {
        return Some(p.to_path_buf());
    }

    if !working_dir.is_empty() {
        let rel = Path::new(working_dir).join(trimmed);
        if rel.is_file() {
            return Some(rel);
        }
    }

    #[cfg(target_os = "linux")]
    let mut search_dirs = vec![
        PathBuf::from("/usr/share/pixmaps"),
        PathBuf::from("/usr/local/share/pixmaps"),
        PathBuf::from("/usr/share/icons/hicolor/48x48/apps"),
        PathBuf::from("/usr/share/icons/hicolor/64x64/apps"),
        PathBuf::from("/usr/share/icons/hicolor/128x128/apps"),
        PathBuf::from("/usr/share/icons/hicolor/256x256/apps"),
        PathBuf::from("/usr/share/icons/hicolor/scalable/apps"),
    ];

    #[cfg(target_os = "windows")]
    let mut search_dirs = vec![
        PathBuf::from(r"C:\Windows\System32"),
        PathBuf::from(r"C:\Program Files"),
        PathBuf::from(r"C:\Program Files (x86)"),
    ];

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let mut search_dirs: Vec<PathBuf> = Vec::new();

    if let Some(home) = dirs::home_dir() {
        #[cfg(target_os = "linux")]
        {
            search_dirs.push(home.join(".local/share/icons"));
            search_dirs.push(home.join(".local/share/icons/hicolor/48x48/apps"));
            search_dirs.push(home.join(".local/share/icons/hicolor/scalable/apps"));
            search_dirs.push(home.join(".icons"));
        }
        #[cfg(target_os = "windows")]
        {
            search_dirs.push(home.join("AppData/Local/Programs"));
        }
    }

    let extensions = ["", "png", "svg", "xpm", "ico", "exe"];
    for dir in search_dirs {
        for ext in extensions {
            let candidate = if ext.is_empty() {
                dir.join(trimmed)
            } else {
                dir.join(format!("{trimmed}.{ext}"))
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

#[cfg(target_os = "linux")]
fn build_item_from_desktop_info(app_info: &gio::DesktopAppInfo) -> DockItem {
    use gio::prelude::*;

    let name = app_info.name().to_string();
    let exec_cmd = app_info
        .commandline()
        .map(|c| c.to_string_lossy().to_string())
        .unwrap_or_default();

    let working_dir = app_info
        .string("Path")
        .map(|s| s.to_string())
        .unwrap_or_default();

    let terminal = app_info.boolean("Terminal");

    let raw_icon = app_info
        .string("Icon")
        .map(|s| s.to_string())
        .or_else(|| {
            app_info
                .icon()
                .and_then(|g| gio::prelude::IconExt::to_string(&g).map(|s| s.to_string()))
        })
        .unwrap_or_else(|| "application-x-executable".to_string());

    let direct_file_icon = if Path::new(&raw_icon).is_file() {
        raw_icon.clone()
    } else if !working_dir.is_empty() && Path::new(&working_dir).join(&raw_icon).is_file() {
        Path::new(&working_dir)
            .join(&raw_icon)
            .to_string_lossy()
            .to_string()
    } else {
        String::new()
    };

    DockItem {
        item_type: "app".to_string(),
        name,
        path: exec_cmd,
        icon: raw_icon,
        custom_icon_path: direct_file_icon,
        working_dir,
        terminal,
        ..DockItem::default()
    }
}

pub fn parse_desktop_file(path: &Path) -> DockItem {
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Aplicación")
        .to_string();

    #[cfg(target_os = "linux")]
    if path.extension().and_then(|e| e.to_str()) == Some("desktop")
        && let Some(app_info) = gio::DesktopAppInfo::from_filename(path)
    {
        let mut item = build_item_from_desktop_info(&app_info);
        if item.path.is_empty() {
            item.path = path.to_string_lossy().to_string();
        }
        return item;
    }

    DockItem {
        item_type: "app".to_string(),
        name: fallback_name,
        path: path.to_string_lossy().to_string(),
        icon: "application-x-executable".to_string(),
        ..DockItem::default()
    }
}

pub fn list_installed_apps() -> Vec<DockItem> {
    #[cfg(target_os = "linux")]
    {
        use gio::prelude::*;

        let mut apps: Vec<DockItem> = gio::AppInfo::all()
            .into_iter()
            .filter(|info| info.should_show())
            .filter_map(|info| {
                if let Ok(desktop_info) = info.clone().downcast::<gio::DesktopAppInfo>() {
                    let item = build_item_from_desktop_info(&desktop_info);
                    if !item.path.is_empty() {
                        return Some(item);
                    }
                }

                let name = info.name().to_string();
                let cmd = info.commandline()?.to_string_lossy().to_string();
                let icon = info
                    .icon()
                    .and_then(|g| gio::prelude::IconExt::to_string(&g).map(|s| s.to_string()))
                    .unwrap_or_else(|| "application-x-executable".to_string());

                Some(DockItem {
                    item_type: "app".to_string(),
                    name,
                    path: cmd,
                    icon,
                    ..DockItem::default()
                })
            })
            .collect();

        apps.sort_by_key(|a| a.name.to_lowercase());
        apps
    }

    #[cfg(target_os = "windows")]
    {
        let mut apps = vec![DockItem {
            item_type: "app".to_string(),
            name: "Calculadora".to_string(),
            path: "calc.exe".to_string(),
            icon: "accessories-calculator".to_string(),
            ..DockItem::default()
        }];

        let scan_dirs = [
            PathBuf::from(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs"),
            dirs::home_dir()
                .map(|h| h.join(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs"))
                .unwrap_or_default(),
        ];

        for base in scan_dirs {
            if base.is_dir() {
                collect_windows_shortcuts(&base, &mut apps);
            }
        }

        apps.sort_by_key(|a| a.name.to_lowercase());
        apps
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "windows")]
fn collect_windows_shortcuts(dir: &Path, out: &mut Vec<DockItem>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_windows_shortcuts(&p, out);
        } else if let Some(ext) = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_lowercase())
            && matches!(ext.as_str(), "lnk" | "exe")
        {
            let name = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Aplicación")
                .to_string();
            out.push(DockItem {
                item_type: "app".to_string(),
                name,
                path: p.to_string_lossy().to_string(),
                icon: "application-x-executable".to_string(),
                ..DockItem::default()
            });
        }
    }
}
