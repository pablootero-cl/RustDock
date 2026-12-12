use crate::config::{
    create_folder_item, detect_folder_icon, load_config, save_config, DockConfig, DockItem,
};
use crate::desktop_integration::register_in_start_menu;
use crate::launcher::{launch_item, open_path_with_default, parse_desktop_file};
use gtk::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

mod config;
mod desktop_integration;
mod dialogs;
#[path = "Apps/docks_ui.rs"]
mod docks_ui;
mod launcher;
mod updater;

use docks_ui::DockApp;

#[allow(dead_code)]
fn add_folder_item(cfg: &mut DockConfig, folder_path: PathBuf) {
    if let Some(item) = create_folder_item(&folder_path) {
        cfg.apps.push(item);
    }
}

#[allow(dead_code)]
fn launch_target(item: &DockItem) {
    if item.item_type == "folder" {
        open_path_with_default(&item.path);
    } else {
        let _ = launch_item(item);
    }
}

#[allow(dead_code)]
fn run_legacy_window() {
    let _ = detect_folder_icon("Carpeta");
    let config = Rc::new(RefCell::new(load_config()));

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title("Dock Lateral");
    window.set_decorated(false);
    window.set_type_hint(gdk::WindowTypeHint::Normal);
    window.set_skip_taskbar_hint(true);
    window.set_skip_pager_hint(true);

    let box_container = gtk::Box::new(gtk::Orientation::Vertical, 6);
    window.add(&box_container);

    let targets = vec![gtk::TargetEntry::new(
        "text/uri-list",
        gtk::TargetFlags::OTHER_APP,
        0,
    )];
    window.drag_dest_set(gtk::DestDefaults::ALL, &targets, gdk::DragAction::COPY);

    {
        let cfg_rc = Rc::clone(&config);
        window.connect_drag_data_received(move |_, drag_ctx, _, _, selection, _, time| {
            let uris = selection.uris();
            let mut mut_cfg = cfg_rc.borrow_mut();
            let mut changed = false;
            for uri in uris {
                let gfile = gio::File::for_uri(uri.as_str());
                if let Some(path) = gfile.path() {
                    if path.is_dir() {
                        add_folder_item(&mut mut_cfg, path);
                        changed = true;
                    } else if path.exists() {
                        mut_cfg.apps.push(parse_desktop_file(&path));
                        changed = true;
                    }
                }
            }
            if changed {
                save_config(&mut_cfg);
            }
            drag_ctx.drag_finish(true, false, time);
        });
    }

    {
        let win_weak = window.downgrade();
        let cfg_rc = Rc::clone(&config);
        window.connect_button_press_event(move |_, event| {
            if event.button() == 3 {
                let menu = gtk::Menu::new();
                let add_folder = gtk::MenuItem::with_label("Agregar carpeta...");
                let quit_item = gtk::MenuItem::with_label("Salir");

                if let Some(win) = win_weak.upgrade() {
                    let cfg_clone = Rc::clone(&cfg_rc);
                    let win_for_dialog = win.clone();
                    add_folder.connect_activate(move |_| {
                        let chooser = gtk::FileChooserNative::new(
                            Some("Seleccionar carpeta"),
                            Some(&win_for_dialog),
                            gtk::FileChooserAction::SelectFolder,
                            Some("Agregar"),
                            Some("Cancelar"),
                        );
                        if chooser.run() == gtk::ResponseType::Accept
                            && let Some(folder) = chooser.filename()
                        {
                            let mut m = cfg_clone.borrow_mut();
                            add_folder_item(&mut m, folder);
                            save_config(&m);
                        }
                    });
                }

                quit_item.connect_activate(|_| gtk::main_quit());
                menu.append(&add_folder);
                menu.append(&gtk::SeparatorMenuItem::new());
                menu.append(&quit_item);
                menu.show_all();
                menu.popup_at_pointer(Some(event));
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }

    if false {
        let sample = DockItem::default();
        launch_target(&sample);
    }

    window.show_all();
}

fn main() {
    gtk::init().expect("No se pudo inicializar GTK3");
    register_in_start_menu();
    let _app = DockApp::new();
    gtk::main();
}
