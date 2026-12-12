use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const ROSTDOCK_PNG_BYTES: &[u8] = include_bytes!("../assets/rostdock.png");
pub const ROSTDOCK_ICO_BYTES: &[u8] = include_bytes!("../assets/rostdock.ico");

pub fn ensure_embedded_icons_on_disk() -> (Option<PathBuf>, Option<PathBuf>) {
    let base_dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("RustDock")
        .join("assets");

    if fs::create_dir_all(&base_dir).is_err() {
        return (None, None);
    }

    let png_path = base_dir.join("rostdock.png");
    let ico_path = base_dir.join("rostdock.ico");

    let png_ok = fs::write(&png_path, ROSTDOCK_PNG_BYTES).is_ok();
    let ico_ok = fs::write(&ico_path, ROSTDOCK_ICO_BYTES).is_ok();

    (
        if png_ok { Some(png_path) } else { None },
        if ico_ok { Some(ico_path) } else { None },
    )
}

pub fn register_in_start_menu() {
    let Some(exe_path) = std::env::current_exe().ok() else {
        return;
    };
    #[cfg_attr(not(target_os = "windows"), allow(unused_variables))]
    let (png_opt, ico_opt) = ensure_embedded_icons_on_disk();

    #[cfg(target_os = "linux")]
    {
        if let Some(data_dir) = dirs::data_local_dir() {
            let icon_dir = data_dir.join("icons/hicolor/128x128/apps");
            let apps_dir = data_dir.join("applications");
            let _ = fs::create_dir_all(&icon_dir);
            let _ = fs::create_dir_all(&apps_dir);

            let installed_png = icon_dir.join("rostdock.png");
            if let Some(ref src_png) = png_opt {
                let _ = fs::copy(src_png, &installed_png);
            } else {
                let _ = fs::write(&installed_png, ROSTDOCK_PNG_BYTES);
            }

            let icon_value = if installed_png.exists() {
                installed_png.to_string_lossy().to_string()
            } else {
                "rostdock".to_string()
            };

            let desktop_entry = format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Version=1.0\n\
                 Name=RustDock\n\
                 Comment=Dock de aplicaciones y carpetas para Linux y Windows\n\
                 Exec=\"{}\"\n\
                 Icon={}\n\
                 Terminal=false\n\
                 Categories=Utility;DesktopSettings;\n\
                 StartupNotify=false\n",
                exe_path.display(),
                icon_value
            );

            let desktop_file = apps_dir.join("rustdock.desktop");
            let _ = fs::write(&desktop_file, desktop_entry);

            let _ = Command::new("update-desktop-database")
                .arg(&apps_dir)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Some(mut start_menu) = dirs::config_dir() {
            // En Windows dirs::config_dir() apunta a AppData\Roaming
            start_menu.push(r"Microsoft\Windows\Start Menu\Programs");
            let _ = fs::create_dir_all(&start_menu);
            let lnk_path = start_menu.join("RustDock.lnk");

            let icon_target = ico_opt
                .filter(|p| p.exists())
                .unwrap_or_else(|| exe_path.clone());

            let escaped_lnk = lnk_path.to_string_lossy().replace('\'', "''");
            let escaped_exe = exe_path.to_string_lossy().replace('\'', "''");
            let escaped_icon = icon_target.to_string_lossy().replace('\'', "''");

            let ps_script = format!(
                "$ws = New-Object -ComObject WScript.Shell; \
                 $sc = $ws.CreateShortcut('{escaped_lnk}'); \
                 $sc.TargetPath = '{escaped_exe}'; \
                 $sc.IconLocation = '{escaped_icon},0'; \
                 $sc.Save()"
            );

            let _ = Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &ps_script])
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = (exe_path, png_opt, ico_opt);
    }
}
