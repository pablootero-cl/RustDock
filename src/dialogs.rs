use crate::config::{DockConfig, DockItem};
use crate::launcher::list_installed_apps;
use crate::updater::{
    ReleaseInfo, UpdatePhase, Updater, open_folder_for_path, open_url_in_browser, releases_url,
    repo_slug, restart_application,
};
use gtk::prelude::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

// Referencia de casillas (checkboxes):
// `true`  = activado (casilla marcada)
// `false` = desactivado (casilla sin marcar)

pub fn show_error(parent: &gtk::Window, msg: &str) {
    let dialog = gtk::MessageDialog::new(
        Some(parent),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Error,
        gtk::ButtonsType::Ok,
        msg,
    );
    dialog.run();
    unsafe {
        dialog.destroy();
    }
}

pub fn show_secondary_bar_position_dialog(
    parent: &gtk::Window,
    primary_pos: &str,
) -> Option<String> {
    let dialog = gtk::Dialog::with_buttons(
        Some("Nueva barra secundaria"),
        Some(parent),
        gtk::DialogFlags::MODAL,
        &[
            ("Crear", gtk::ResponseType::Ok),
            ("Cancelar", gtk::ResponseType::Cancel),
        ],
    );
    dialog.set_default_size(320, -1);

    let area = dialog.content_area();
    area.set_spacing(10);
    area.set_margin_start(16);
    area.set_margin_end(16);
    area.set_margin_top(16);
    area.set_margin_bottom(16);

    let lbl = gtk::Label::new(Some(
        "Elige la ubicación de la nueva barra (iniciará vacía):",
    ));
    lbl.set_halign(gtk::Align::Start);

    let combo = gtk::ComboBoxText::new();
    let candidates = ["right", "top", "bottom", "left"];
    let mut default_id = None;
    for pos in candidates {
        if pos == primary_pos {
            continue;
        }
        let label = match pos {
            "left" => "Izquierda",
            "right" => "Derecha",
            "top" => "Arriba",
            _ => "Abajo",
        };
        combo.append(Some(pos), label);
        if default_id.is_none() {
            default_id = Some(pos);
        }
    }
    if let Some(id) = default_id {
        combo.set_active_id(Some(id));
    }

    area.add(&lbl);
    area.add(&combo);
    dialog.show_all();

    let result = if dialog.run() == gtk::ResponseType::Ok {
        combo.active_id().map(|s| s.to_string())
    } else {
        None
    };

    unsafe {
        dialog.destroy();
    }
    result
}

pub fn show_rename_dialog(parent: &gtk::Window, current_name: &str) -> Option<String> {
    let dialog = gtk::Dialog::with_buttons(
        Some("Renombrar elemento"),
        Some(parent),
        gtk::DialogFlags::MODAL,
        &[
            ("Guardar", gtk::ResponseType::Ok),
            ("Cancelar", gtk::ResponseType::Cancel),
        ],
    );
    dialog.set_default_size(300, -1);

    let area = dialog.content_area();
    area.set_margin_start(14);
    area.set_margin_end(14);
    area.set_margin_top(14);
    area.set_margin_bottom(14);

    let entry = gtk::Entry::new();
    entry.set_text(current_name);
    entry.set_activates_default(true);
    dialog.set_default_response(gtk::ResponseType::Ok);
    area.add(&entry);
    dialog.show_all();

    let result = if dialog.run() == gtk::ResponseType::Ok {
        let text = entry.text().trim().to_string();
        if text.is_empty() { None } else { Some(text) }
    } else {
        None
    };

    unsafe {
        dialog.destroy();
    }
    result
}

pub fn show_folder_customizer(parent: &gtk::Window, item: &mut DockItem) -> bool {
    let dialog = gtk::Dialog::with_buttons(
        Some("Personalizar Carpeta"),
        Some(parent),
        gtk::DialogFlags::MODAL,
        &[
            ("Guardar", gtk::ResponseType::Ok),
            ("Cancelar", gtk::ResponseType::Cancel),
        ],
    );
    dialog.set_default_size(360, -1);

    let content = dialog.content_area();
    content.set_spacing(10);
    content.set_margin_start(16);
    content.set_margin_end(16);
    content.set_margin_top(16);
    content.set_margin_bottom(16);

    // 1. Icono del tema
    let lbl_icon = gtk::Label::new(None);
    lbl_icon.set_markup("<b>Estilo / Categoría de Icono:</b>");
    lbl_icon.set_halign(gtk::Align::Start);

    let combo_icon = gtk::ComboBoxText::new();
    let icon_options = [
        ("folder", "Carpeta Genérica"),
        ("folder-download", "Carpeta de Descargas"),
        ("folder-documents", "Carpeta de Documentos"),
        ("folder-pictures", "Carpeta de Imágenes"),
        ("folder-music", "Carpeta de Música"),
        ("folder-videos", "Carpeta de Videos"),
        ("user-desktop", "Carpeta de Escritorio"),
        ("emblem-favorite", "Carpeta Favoritos / Estrella"),
    ];
    for (id, label) in icon_options {
        combo_icon.append(Some(id), label);
    }
    combo_icon.set_active_id(Some(&item.icon));

    content.add(&lbl_icon);
    content.add(&combo_icon);
    content.add(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // 2. Imagen personalizada
    let lbl_custom = gtk::Label::new(None);
    lbl_custom.set_markup("<b>Imagen personalizada (PNG / SVG):</b>");
    lbl_custom.set_halign(gtk::Align::Start);

    let file_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let file_btn = gtk::FileChooserButton::new(
        "Seleccionar Icono Personalizado",
        gtk::FileChooserAction::Open,
    );
    if !item.custom_icon_path.is_empty() && Path::new(&item.custom_icon_path).exists() {
        file_btn.set_filename(&item.custom_icon_path);
    }
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Imágenes (PNG, SVG)"));
    filter.add_mime_type("image/png");
    filter.add_mime_type("image/svg+xml");
    file_btn.add_filter(filter);

    let clear_btn = gtk::Button::with_label("Limpiar");
    {
        let fb = file_btn.clone();
        clear_btn.connect_clicked(move |_| {
            fb.unselect_all();
        });
    }
    file_row.pack_start(&file_btn, true, true, 0);
    file_row.pack_start(&clear_btn, false, false, 0);

    content.add(&lbl_custom);
    content.add(&file_row);
    content.add(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // 3. Insignia de color
    let lbl_badge = gtk::Label::new(None);
    lbl_badge.set_markup("<b>Insignia de Color Identificativa:</b>");
    lbl_badge.set_halign(gtk::Align::Start);

    let combo_badge = gtk::ComboBoxText::new();
    for (val, label) in [
        ("none", "Ninguna"),
        ("red", "Rojo"),
        ("green", "Verde"),
        ("blue", "Azul"),
        ("yellow", "Amarillo"),
    ] {
        combo_badge.append(Some(val), label);
    }
    combo_badge.set_active_id(Some(&item.badge_color));

    content.add(&lbl_badge);
    content.add(&combo_badge);
    content.add(&gtk::Separator::new(gtk::Orientation::Horizontal));

    // 4. Opciones de texto y contador (true = activado / casilla marcada, false = desactivado / sin marcar)
    let chk_show_name = gtk::CheckButton::with_label(
        "Mostrar nombre visible permanentemente (true = activado / false = desactivado)",
    );
    chk_show_name.set_active(item.show_name);

    let chk_show_count = gtk::CheckButton::with_label(
        "Mostrar cantidad en la esquina (true = activado / false = desactivado)",
    );
    chk_show_count.set_active(item.show_count);

    content.add(&chk_show_name);
    content.add(&chk_show_count);

    dialog.show_all();
    let accepted = dialog.run() == gtk::ResponseType::Ok;
    if accepted {
        item.icon = combo_icon
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "folder".to_string());
        item.custom_icon_path = file_btn
            .filename()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        item.badge_color = combo_badge
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "none".to_string());
        item.show_name = chk_show_name.is_active();
        item.show_count = chk_show_count.is_active();
    }

    unsafe {
        dialog.destroy();
    }
    accepted
}

pub fn show_app_picker_dialog(parent: &gtk::Window) -> Option<DockItem> {
    let apps = list_installed_apps();
    let dialog = gtk::Dialog::with_buttons(
        Some("Agregar Aplicación"),
        Some(parent),
        gtk::DialogFlags::MODAL,
        &[
            ("Agregar", gtk::ResponseType::Ok),
            ("Cancelar", gtk::ResponseType::Cancel),
        ],
    );
    dialog.set_default_size(380, 420);

    let content = dialog.content_area();
    content.set_spacing(8);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content.set_margin_top(12);
    content.set_margin_bottom(12);

    let search_entry = gtk::SearchEntry::new();
    search_entry.set_placeholder_text(Some("Buscar aplicación instalada..."));
    content.add(&search_entry);

    let scrolled = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    scrolled.set_vexpand(true);
    let listbox = gtk::ListBox::new();
    scrolled.add(&listbox);
    content.add(&scrolled);

    let theme = gtk::IconTheme::default();
    for (idx, app) in apps.iter().enumerate() {
        let row = gtk::ListBoxRow::new();
        row.set_widget_name(&idx.to_string());
        let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hbox.set_margin_start(6);
        hbox.set_margin_end(6);
        hbox.set_margin_top(4);
        hbox.set_margin_bottom(4);

        let img = if !app.custom_icon_path.is_empty() && Path::new(&app.custom_icon_path).exists() {
            gdk_pixbuf::Pixbuf::from_file_at_scale(&app.custom_icon_path, 24, 24, true)
                .ok()
                .map(|pb| gtk::Image::from_pixbuf(Some(&pb)))
                .unwrap_or_else(|| {
                    gtk::Image::from_icon_name(
                        Some("application-x-executable"),
                        gtk::IconSize::LargeToolbar,
                    )
                })
        } else if let Some(ref th) = theme {
            th.load_icon(&app.icon, 24, gtk::IconLookupFlags::FORCE_SIZE)
                .ok()
                .flatten()
                .map(|pb| gtk::Image::from_pixbuf(Some(&pb)))
                .unwrap_or_else(|| {
                    gtk::Image::from_icon_name(
                        Some("application-x-executable"),
                        gtk::IconSize::LargeToolbar,
                    )
                })
        } else {
            gtk::Image::from_icon_name(
                Some("application-x-executable"),
                gtk::IconSize::LargeToolbar,
            )
        };

        let lbl = gtk::Label::new(Some(&app.name));
        lbl.set_halign(gtk::Align::Start);
        hbox.pack_start(&img, false, false, 0);
        hbox.pack_start(&lbl, true, true, 0);
        row.add(&hbox);
        listbox.add(&row);
    }

    let search_for_filter = search_entry.clone();
    {
        let apps_ref = apps.clone();
        listbox.set_filter_func(Some(Box::new(move |row| {
            let query = search_for_filter.text().to_lowercase();
            if query.is_empty() {
                return true;
            }
            if let Ok(idx) = row.widget_name().parse::<usize>()
                && let Some(item) = apps_ref.get(idx)
            {
                return item.name.to_lowercase().contains(&query);
            }
            true
        })));
    }

    {
        let lb = listbox.clone();
        search_entry.connect_search_changed(move |_| {
            lb.invalidate_filter();
        });
    }

    {
        let dlg = dialog.clone();
        listbox.connect_row_activated(move |_, _| {
            dlg.response(gtk::ResponseType::Ok);
        });
    }

    dialog.show_all();
    let selected = if dialog.run() == gtk::ResponseType::Ok {
        listbox
            .selected_row()
            .and_then(|r| r.widget_name().parse::<usize>().ok())
            .and_then(|idx| apps.get(idx).cloned())
    } else {
        None
    };

    unsafe {
        dialog.destroy();
    }
    selected
}

pub fn show_settings_dialog(parent: &gtk::Window, cfg: &mut DockConfig) -> bool {
    let dialog = gtk::Dialog::with_buttons(
        Some("Ajustes del Dock"),
        Some(parent),
        gtk::DialogFlags::MODAL,
        &[
            ("Guardar", gtk::ResponseType::Ok),
            ("Cancelar", gtk::ResponseType::Cancel),
        ],
    );
    dialog.set_default_size(360, -1);

    let box_area = dialog.content_area();
    box_area.set_spacing(10);
    box_area.set_margin_start(16);
    box_area.set_margin_end(16);
    box_area.set_margin_top(16);
    box_area.set_margin_bottom(16);

    let lbl_ref = gtk::Label::new(Some(
        "Referencia de casillas: true = activado (marcada) | false = desactivado (sin marcar)",
    ));
    lbl_ref.set_halign(gtk::Align::Start);

    let lbl_pos = gtk::Label::new(Some("Posición en pantalla:"));
    lbl_pos.set_halign(gtk::Align::Start);
    let combo_pos = gtk::ComboBoxText::new();
    for (id, label) in [
        ("left", "Izquierda"),
        ("right", "Derecha"),
        ("top", "Arriba"),
        ("bottom", "Abajo"),
    ] {
        combo_pos.append(Some(id), label);
    }
    combo_pos.set_active_id(Some(&cfg.position));

    let lbl_size = gtk::Label::new(Some("Tamaño de iconos (px):"));
    lbl_size.set_halign(gtk::Align::Start);
    let spin_size = gtk::SpinButton::with_range(24.0, 128.0, 1.0);
    spin_size.set_value(cfg.icon_size as f64);

    let lbl_bar = gtk::Label::new(Some("Grosor del Dock (px):"));
    lbl_bar.set_halign(gtk::Align::Start);
    let spin_bar = gtk::SpinButton::with_range(32.0, 200.0, 1.0);
    spin_bar.set_value(cfg.bar_thickness as f64);

    let lbl_opacity = gtk::Label::new(Some("Opacidad del fondo (%):"));
    lbl_opacity.set_halign(gtk::Align::Start);
    let scale_opacity = gtk::Scale::with_range(gtk::Orientation::Horizontal, 10.0, 100.0, 5.0);
    scale_opacity.set_value(cfg.opacity as f64);

    let chk_above = gtk::CheckButton::with_label(
        "Mantener siempre por encima (true = activado / false = desactivado)",
    );
    chk_above.set_active(cfg.keep_above);

    let chk_add_btn = gtk::CheckButton::with_label(
        "Mostrar botón rápido '+' (true = activado / false = desactivado)",
    );
    chk_add_btn.set_active(cfg.show_add_button);

    let chk_auto_hide = gtk::CheckButton::with_label(
        "Ocultar automáticamente (true = activado / false = desactivado)",
    );
    chk_auto_hide.set_active(cfg.auto_hide);

    let lbl_delay = gtk::Label::new(Some("Tiempo antes de ocultar (0 = inmediato, 1-3 s):"));
    lbl_delay.set_halign(gtk::Align::Start);
    let spin_delay = gtk::SpinButton::with_range(0.0, 3.0, 1.0);
    spin_delay.set_value(cfg.hide_delay_secs.clamp(0, 3) as f64);

    let lbl_edge_margin = gtk::Label::new(Some(
        "Margen de detección del borde (px, barra principal y secundaria):",
    ));
    lbl_edge_margin.set_halign(gtk::Align::Start);
    let spin_edge_margin = gtk::SpinButton::with_range(0.0, 100.0, 1.0);
    spin_edge_margin.set_value(cfg.edge_margin.clamp(0, 100) as f64);

    let chk_hover_zoom = gtk::CheckButton::with_label(
        "Animación aumento de icono (true = activado / false = desactivado)",
    );
    chk_hover_zoom.set_active(cfg.hover_zoom);

    let lbl_zoom_pct = gtk::Label::new(Some("Proporción de aumento al pasar el ratón (%):"));
    lbl_zoom_pct.set_halign(gtk::Align::Start);
    let spin_zoom_pct = gtk::SpinButton::with_range(1.0, 50.0, 1.0);
    spin_zoom_pct.set_value(cfg.hover_zoom_pct.clamp(1.0, 50.0));

    for w in [
        lbl_ref.upcast_ref::<gtk::Widget>(),
        lbl_pos.upcast_ref(),
        combo_pos.upcast_ref(),
        lbl_size.upcast_ref(),
        spin_size.upcast_ref(),
        lbl_bar.upcast_ref(),
        spin_bar.upcast_ref(),
        lbl_opacity.upcast_ref(),
        scale_opacity.upcast_ref(),
        chk_above.upcast_ref(),
        chk_add_btn.upcast_ref(),
        chk_auto_hide.upcast_ref(),
        lbl_delay.upcast_ref(),
        spin_delay.upcast_ref(),
        lbl_edge_margin.upcast_ref(),
        spin_edge_margin.upcast_ref(),
        chk_hover_zoom.upcast_ref(),
        lbl_zoom_pct.upcast_ref(),
        spin_zoom_pct.upcast_ref(),
    ] {
        box_area.add(w);
    }

    dialog.show_all();
    let saved = dialog.run() == gtk::ResponseType::Ok;
    if saved {
        if let Some(pos) = combo_pos.active_id() {
            cfg.position = pos.to_string();
        }
        cfg.icon_size = spin_size.value().round() as i32;
        cfg.bar_thickness = spin_bar.value().round() as i32;
        cfg.opacity = scale_opacity.value().round() as i32;
        cfg.keep_above = chk_above.is_active();
        cfg.show_add_button = chk_add_btn.is_active();
        cfg.auto_hide = chk_auto_hide.is_active();
        cfg.hide_delay_secs = (spin_delay.value().round() as i32).clamp(0, 3);
        cfg.edge_margin = (spin_edge_margin.value().round() as i32).clamp(0, 100);
        cfg.hover_zoom = chk_hover_zoom.is_active();
        cfg.hover_zoom_pct = spin_zoom_pct.value().clamp(1.0, 50.0);
    }

    unsafe {
        dialog.destroy();
    }
    saved
}

fn format_update_phase(phase: &UpdatePhase) -> String {
    match phase {
        UpdatePhase::Idle => "Listo para comprobar".to_string(),
        UpdatePhase::Checking => "Consultando GitHub Releases...".to_string(),
        UpdatePhase::UpToDate(ver) => format!("Ya tienes la última versión (v{ver})"),
        UpdatePhase::Available(info) => format!(
            "Disponible {}: {}",
            info.version,
            info.asset_name.as_deref().unwrap_or("paquete .zip")
        ),
        UpdatePhase::Downloading(asset) => format!("Descargando {asset}..."),
        UpdatePhase::AppliedReadyToRestart { new_version, .. } => {
            format!("Actualizado a {new_version}. Listo para reiniciar.")
        }
        UpdatePhase::DownloadedManual {
            new_version,
            reason,
            ..
        } => format!("Versión {new_version} descargada para instalación manual ({reason})"),
        UpdatePhase::Error(err) => format!("Error: {err}"),
    }
}

pub fn show_updater_dialog(parent: &gtk::Window, updater: &Updater) {
    let dialog = gtk::Dialog::with_buttons(
        Some(&format!("Actualizaciones — {}", repo_slug())),
        Some(parent),
        gtk::DialogFlags::MODAL,
        &[
            ("Buscar actualizaciones", gtk::ResponseType::Apply),
            ("Abrir Releases", gtk::ResponseType::Other(1)),
            ("Cerrar", gtk::ResponseType::Close),
        ],
    );
    dialog.set_default_size(440, 320);

    let area = dialog.content_area();
    area.set_spacing(10);
    area.set_margin_start(16);
    area.set_margin_end(16);
    area.set_margin_top(16);
    area.set_margin_bottom(16);

    let lbl_ver = gtk::Label::new(Some(&format!(
        "Versión actual: v{}  |  Repositorio: {}",
        env!("CARGO_PKG_VERSION"),
        repo_slug()
    )));
    lbl_ver.set_halign(gtk::Align::Start);

    let lbl_status = gtk::Label::new(Some(&format!(
        "Estado: {}",
        format_update_phase(&updater.phase())
    )));
    lbl_status.set_halign(gtk::Align::Start);
    lbl_status.set_line_wrap(true);

    let notes_scroll = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
    notes_scroll.set_vexpand(true);
    notes_scroll.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);

    let lbl_notes = gtk::Label::new(None);
    lbl_notes.set_halign(gtk::Align::Start);
    lbl_notes.set_valign(gtk::Align::Start);
    lbl_notes.set_line_wrap(true);
    lbl_notes.set_selectable(true);
    notes_scroll.add(&lbl_notes);

    let btn_install = gtk::Button::with_label("Descargar e instalar actualización");
    btn_install.set_sensitive(false);

    let btn_restart = gtk::Button::with_label("Reiniciar ahora");
    btn_restart.set_sensitive(false);

    let btn_open_folder = gtk::Button::with_label("Abrir carpeta del paquete");
    btn_open_folder.set_sensitive(false);

    area.add(&lbl_ver);
    area.add(&lbl_status);
    area.add(&notes_scroll);
    area.add(&btn_install);
    area.add(&btn_restart);
    area.add(&btn_open_folder);

    let current_info: Rc<RefCell<Option<ReleaseInfo>>> = Rc::new(RefCell::new(None));
    let pending_bin: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
    let pending_zip: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));

    {
        let lbl = lbl_status.clone();
        let lbl_n = lbl_notes.clone();
        let b_inst = btn_install.clone();
        let b_rest = btn_restart.clone();
        let b_fold = btn_open_folder.clone();
        let info_rc = current_info.clone();
        let bin_rc = pending_bin.clone();
        let zip_rc = pending_zip.clone();
        let shared_state = Arc::clone(&updater.state);
        let auto_chk = updater.auto_check;

        btn_install.connect_clicked(move |_| {
            let Some(release) = info_rc.borrow().clone() else {
                return;
            };
            b_inst.set_sensitive(false);
            lbl.set_text(&format!("Estado: Descargando {}...", release.version));

            let result_slot: Arc<std::sync::Mutex<Option<UpdatePhase>>> =
                Arc::new(std::sync::Mutex::new(None));
            let result_writer = Arc::clone(&result_slot);

            let u = Updater {
                auto_check: auto_chk,
                state: Arc::clone(&shared_state),
            };

            u.install_update_async(release, move |phase| {
                if let Ok(mut guard) = result_writer.lock() {
                    *guard = Some(phase);
                }
            });

            let lbl_c = lbl.clone();
            let lbl_n_c = lbl_n.clone();
            let b_rest_c = b_rest.clone();
            let b_fold_c = b_fold.clone();
            let bin_c = bin_rc.clone();
            let zip_c = zip_rc.clone();
            glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
                let maybe_phase = result_slot.lock().ok().and_then(|mut g| g.take());
                let Some(phase) = maybe_phase else {
                    return glib::ControlFlow::Continue;
                };

                lbl_c.set_text(&format!("Estado: {}", format_update_phase(&phase)));
                match phase {
                    UpdatePhase::AppliedReadyToRestart {
                        zip_path, bin_path, ..
                    } => {
                        *zip_c.borrow_mut() = Some(zip_path);
                        *bin_c.borrow_mut() = Some(bin_path);
                        b_rest_c.set_sensitive(true);
                        b_fold_c.set_sensitive(true);
                        lbl_n_c.set_text("");
                    }
                    UpdatePhase::DownloadedManual { zip_path, .. } => {
                        open_folder_for_path(&zip_path);
                        *zip_c.borrow_mut() = Some(zip_path);
                        b_fold_c.set_sensitive(true);
                    }
                    _ => {}
                }
                glib::ControlFlow::Break
            });
        });
    }

    {
        let bin_rc = pending_bin.clone();
        btn_restart.connect_clicked(move |_| {
            if let Some(ref bin) = *bin_rc.borrow() {
                restart_application(bin);
            }
        });
    }

    {
        let zip_rc = pending_zip.clone();
        btn_open_folder.connect_clicked(move |_| {
            if let Some(ref zip) = *zip_rc.borrow() {
                open_folder_for_path(zip);
            }
        });
    }

    dialog.show_all();

    loop {
        match dialog.run() {
            gtk::ResponseType::Apply => {
                lbl_status.set_text("Estado: Consultando GitHub Releases...");
                lbl_notes.set_text("");
                btn_install.set_sensitive(false);

                let result_slot: Arc<std::sync::Mutex<Option<UpdatePhase>>> =
                    Arc::new(std::sync::Mutex::new(None));
                let result_writer = Arc::clone(&result_slot);

                updater.check_async(move |phase| {
                    if let Ok(mut guard) = result_writer.lock() {
                        *guard = Some(phase);
                    }
                });

                let lbl_c = lbl_status.clone();
                let lbl_n_c = lbl_notes.clone();
                let b_inst_c = btn_install.clone();
                let b_rest_c = btn_restart.clone();
                let b_fold_c = btn_open_folder.clone();
                let info_c = current_info.clone();
                let bin_c = pending_bin.clone();
                let zip_c = pending_zip.clone();

                glib::timeout_add_local(std::time::Duration::from_millis(80), move || {
                    let maybe_phase = result_slot.lock().ok().and_then(|mut g| g.take());
                    let Some(phase) = maybe_phase else {
                        return glib::ControlFlow::Continue;
                    };

                    lbl_c.set_text(&format!("Estado: {}", format_update_phase(&phase)));
                    match phase {
                        UpdatePhase::Available(ref info) => {
                            *info_c.borrow_mut() = Some(info.clone());
                            b_inst_c.set_sensitive(info.asset_download_url.is_some());
                            if !info.notes.trim().is_empty() {
                                lbl_n_c.set_text(&format!(
                                    "Notas de la versión:\n{}",
                                    info.notes.trim()
                                ));
                            } else {
                                lbl_n_c.set_text("Sin notas adicionales en este release.");
                            }
                        }
                        UpdatePhase::AppliedReadyToRestart {
                            zip_path, bin_path, ..
                        } => {
                            *zip_c.borrow_mut() = Some(zip_path);
                            *bin_c.borrow_mut() = Some(bin_path);
                            b_rest_c.set_sensitive(true);
                            b_fold_c.set_sensitive(true);
                        }
                        UpdatePhase::DownloadedManual { zip_path, .. } => {
                            *zip_c.borrow_mut() = Some(zip_path);
                            b_fold_c.set_sensitive(true);
                        }
                        _ => {
                            *info_c.borrow_mut() = None;
                            b_inst_c.set_sensitive(false);
                        }
                    }
                    glib::ControlFlow::Break
                });
            }
            gtk::ResponseType::Other(1) => {
                open_url_in_browser(releases_url());
            }
            _ => break,
        }
    }

    unsafe {
        dialog.destroy();
    }
}
