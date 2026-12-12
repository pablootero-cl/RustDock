use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// Referencia de estado booleano en configuración y casillas (checkboxes):
// `true`  = activado (casilla marcada)
// `false` = desactivado (casilla sin marcar)

pub const ALL_DOCK_POSITIONS: &[&str] = &["left", "right", "top", "bottom"];

pub fn available_secondary_positions(primary_pos: &str) -> Vec<&'static str> {
    ALL_DOCK_POSITIONS
        .iter()
        .copied()
        .filter(|&pos| pos != primary_pos)
        .collect()
}

pub fn next_non_overlapping_position(primary_pos: &str, current_sec_pos: &str) -> Option<String> {
    let candidates = available_secondary_positions(primary_pos);
    if candidates.is_empty() {
        return None;
    }
    if let Some(idx) = candidates.iter().position(|&p| p == current_sec_pos) {
        let next_idx = (idx + 1) % candidates.len();
        Some(candidates[next_idx].to_string())
    } else {
        Some(candidates[0].to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DockItem {
    #[serde(rename = "type")]
    pub item_type: String, // "app" | "folder"
    pub name: String,
    pub path: String,
    pub icon: String,
    pub custom_icon_path: String,
    pub working_dir: String,
    pub terminal: bool,
    pub badge_color: String, // "none" | "red" | "green" | "blue" | "yellow"
    pub show_name: bool,
    pub show_count: bool,
}

impl Default for DockItem {
    fn default() -> Self {
        Self {
            item_type: "app".to_string(),
            name: String::new(),
            path: String::new(),
            icon: "application-x-executable".to_string(),
            custom_icon_path: String::new(),
            working_dir: String::new(),
            terminal: false, // false = desactivado
            badge_color: "none".to_string(),
            show_name: false,  // false = desactivado
            show_count: false, // false = desactivado
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SecondaryBarConfig {
    pub position: String,     // "left" | "right" | "top" | "bottom"
    pub auto_hide: bool,      // true = activado, false = desactivado
    pub hide_delay_secs: i32, // 0 = inmediato, 1..=3 segundos
    pub hidden: bool,         // true = oculta manualmente sin borrar, false = visible
    pub apps: Vec<DockItem>,
}

impl Default for SecondaryBarConfig {
    fn default() -> Self {
        Self {
            position: "right".to_string(),
            auto_hide: false, // false = desactivado
            hide_delay_secs: 1,
            hidden: false, // false = visible
            apps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    pub position: String, // "left" | "right" | "top" | "bottom"
    pub icon_size: i32,
    pub bar_thickness: i32,
    pub opacity: i32,
    pub keep_above: bool,      // true = activado, false = desactivado
    pub show_add_button: bool, // true = activado, false = desactivado
    pub auto_hide: bool,       // true = activado, false = desactivado
    pub hide_delay_secs: i32,  // 0 = inmediato, 1..=3 segundos
    pub edge_margin: i32,      // margen de activación en píxeles (ej. 1..=40)
    pub hover_zoom: bool,      // true = activado, false = desactivado
    pub hover_zoom_pct: f64,   // porcentaje de aumento al pasar el ratón (ej. 25.0 = +25%)
    pub apps: Vec<DockItem>,
    pub secondary_bar: Option<SecondaryBarConfig>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            position: "left".to_string(),
            icon_size: 30,
            bar_thickness: 45,
            opacity: 85,
            keep_above: false,     // false = desactivado
            show_add_button: true, // true = activado
            auto_hide: false,      // false = desactivado
            hide_delay_secs: 1,
            edge_margin: 6,
            hover_zoom: true, // true = activado
            hover_zoom_pct: 25.0,
            apps: vec![default_calculator_item()],
            secondary_bar: Some(SecondaryBarConfig {
                position: "right".to_string(),
                auto_hide: false, // false = desactivado
                hide_delay_secs: 1,
                hidden: false, // false = visible
                apps: Vec::new(),
            }),
        }
    }
}

pub fn default_calculator_item() -> DockItem {
    #[cfg(target_os = "windows")]
    let calc_cmd = "calc.exe".to_string();

    #[cfg(target_os = "linux")]
    let calc_cmd = {
        let candidates = [
            "gnome-calculator",
            "qalculate-gtk",
            "xfce4-calculator",
            "kcalc",
            "mate-calc",
        ];
        candidates
            .iter()
            .find(|cmd| {
                Command::new("which")
                    .arg(cmd)
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false)
            })
            .copied()
            .unwrap_or("gnome-calculator")
            .to_string()
    };

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let calc_cmd = "calculator".to_string();

    DockItem {
        item_type: "app".to_string(),
        name: "Calculadora".to_string(),
        path: calc_cmd,
        icon: "accessories-calculator".to_string(),
        ..DockItem::default()
    }
}

pub fn config_path() -> PathBuf {
    let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    path.push("mydock_config.json");
    path
}

pub fn load_config() -> DockConfig {
    let path = config_path();
    if let Ok(content) = fs::read_to_string(&path)
        && let Ok(mut cfg) = serde_json::from_str::<DockConfig>(&content)
    {
        cfg.hide_delay_secs = cfg.hide_delay_secs.clamp(0, 3);
        cfg.edge_margin = cfg.edge_margin.clamp(1, 40);
        cfg.hover_zoom_pct = cfg.hover_zoom_pct.clamp(1.0, 50.0);
        if let Some(ref mut sec) = cfg.secondary_bar {
            sec.hide_delay_secs = sec.hide_delay_secs.clamp(0, 3);
            if sec.position == cfg.position
                && let Some(safe_pos) = next_non_overlapping_position(&cfg.position, &sec.position)
            {
                sec.position = safe_pos;
            }
        }
        return cfg;
    }
    let cfg = DockConfig::default();
    save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &DockConfig) {
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, json);
    }
}

pub fn detect_folder_icon(folder_name: &str) -> &'static str {
    let lower = folder_name.to_lowercase();
    if lower.contains("descarga") || lower.contains("download") {
        "folder-download"
    } else if lower.contains("document") || lower.contains("doc") {
        "folder-documents"
    } else if lower.contains("imagen") || lower.contains("picture") || lower.contains("foto") {
        "folder-pictures"
    } else if lower.contains("música") || lower.contains("musica") || lower.contains("music") {
        "folder-music"
    } else if lower.contains("video") {
        "folder-videos"
    } else {
        "folder"
    }
}

pub fn create_folder_item(folder_path: &Path) -> Option<DockItem> {
    if !folder_path.is_dir() {
        return None;
    }
    let folder_name = folder_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Carpeta")
        .to_string();

    Some(DockItem {
        item_type: "folder".to_string(),
        name: folder_name.clone(),
        path: folder_path.to_string_lossy().to_string(),
        icon: detect_folder_icon(&folder_name).to_string(),
        ..DockItem::default()
    })
}

pub fn count_visible_entries(folder_path: &str) -> Option<usize> {
    let entries = fs::read_dir(folder_path).ok()?;
    let count = entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .map(|s| !s.starts_with('.'))
                .unwrap_or(false)
        })
        .count();
    Some(count)
}
