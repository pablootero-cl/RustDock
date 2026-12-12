use crate::config::{
    DockConfig, DockItem, SecondaryBarConfig, available_secondary_positions, count_visible_entries,
    create_folder_item, load_config, next_non_overlapping_position, save_config,
};
use crate::dialogs::{
    show_app_picker_dialog, show_error, show_folder_customizer, show_rename_dialog,
    show_secondary_bar_position_dialog, show_settings_dialog, show_updater_dialog,
};
use crate::launcher::{launch_item, open_path_with_default, parse_desktop_file, resolve_icon_file};
use crate::updater::Updater;
use gdk_pixbuf::{InterpType, Pixbuf};
use gio::prelude::*;
use gtk::prelude::*;
use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

// Referencia de estado booleano en configuración y casillas (checkboxes):
// `true`  = activado (casilla marcada)
// `false` = desactivado (casilla sin marcar)

const DOCK_ITEM_MIME: &str = "application/x-rustdock-index";
const ANIM_DURATION_MS: f64 = 360.0;
const HOVER_ZOOM_DURATION_MS: f64 = 140.0;

pub fn is_kde_session() -> bool {
    let check_var = |key: &str| -> bool {
        std::env::var(key)
            .map(|v| {
                let up = v.to_uppercase();
                up.contains("KDE") || up.contains("PLASMA")
            })
            .unwrap_or(false)
    };

    check_var("XDG_CURRENT_DESKTOP")
        || check_var("DESKTOP_SESSION")
        || check_var("KDE_SESSION_VERSION")
        || std::env::var("KDE_FULL_SESSION")
            .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
            .unwrap_or(false)
}

pub fn is_windows_session() -> bool {
    cfg!(target_os = "windows")
}

fn quit_dock_cleanly() {
    while gtk::events_pending() {
        gtk::main_iteration_do(false);
    }
    gtk::main_quit();
    glib::idle_add_once(|| {
        std::process::exit(0);
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SlidePhase {
    IdleVisible,
    IdleHidden,
    SlidingIn,
    SlidingOut,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ZoomDir {
    Idle,
    ZoomingIn,
    ZoomingOut,
}

#[derive(Clone, Copy)]
struct ItemRenderStyle {
    icon_sz: i32,
    is_vertical: bool,
    hover_zoom: bool,
    zoom_factor: f64,
    is_secondary: bool,
}

struct HoverIconAnim {
    base_pixbuf: Option<Pixbuf>,
    image: gtk::Image,
    base_size: i32,
    zoom_factor: f64,
    current_scale: f64,
    start_scale: f64,
    target_scale: f64,
    start_time: Option<Instant>,
    dir: ZoomDir,
}

struct SecondaryBarWindow {
    window: gtk::Window,
    main_box: gtk::Box,
    hide_deadline: RefCell<Option<Instant>>,
    slide_phase: RefCell<SlidePhase>,
    slide_start: RefCell<Option<Instant>>,
    slide_progress: RefCell<f64>,
    hover_anims: RefCell<Vec<Rc<RefCell<HoverIconAnim>>>>,
}

pub struct DockApp {
    pub window: gtk::Window,
    pub main_box: gtk::Box,
    pub css_provider: gtk::CssProvider,
    pub config: RefCell<DockConfig>,
    pub hide_deadline: RefCell<Option<Instant>>,
    pub slide_phase: RefCell<SlidePhase>,
    pub slide_start: RefCell<Option<Instant>>,
    pub slide_progress: RefCell<f64>, // 0.0 = oculto fuera del borde, 1.0 = visible en pantalla
    pub is_kde: bool,
    pub is_windows: bool,
    hover_anims: RefCell<Vec<Rc<RefCell<HoverIconAnim>>>>,
    secondary: RefCell<Option<SecondaryBarWindow>>,
}

impl DockApp {
    fn uses_floating_utility_hints(is_kde: bool, is_windows: bool) -> bool {
        is_kde || is_windows
    }

    fn configure_dock_window_hints(win: &gtk::Window, is_kde: bool, is_windows: bool) {
        win.set_decorated(false);
        if Self::uses_floating_utility_hints(is_kde, is_windows) {
            win.set_type_hint(gdk::WindowTypeHint::Utility);
            win.set_resizable(false);
        } else {
            win.set_type_hint(gdk::WindowTypeHint::Dock);
        }
        win.set_skip_taskbar_hint(true);
        win.set_skip_pager_hint(true);
        win.add_events(
            gdk::EventMask::POINTER_MOTION_MASK
                | gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK,
        );
    }

    pub fn new() -> Rc<Self> {
        let config = load_config();
        let is_kde = is_kde_session();
        let is_windows = is_windows_session();
        let initial_progress = if config.auto_hide { 0.0 } else { 1.0 };
        let initial_phase = if config.auto_hide {
            SlidePhase::IdleHidden
        } else {
            SlidePhase::IdleVisible
        };

        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("Dock Principal");
        Self::configure_dock_window_hints(&window, is_kde, is_windows);

        let main_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        main_box.set_margin_top(6);
        main_box.set_margin_bottom(6);
        main_box.set_margin_start(6);
        main_box.set_margin_end(6);
        window.add(&main_box);

        let css_provider = gtk::CssProvider::new();
        if let Some(screen) = gdk::Screen::default() {
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &css_provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        let app = Rc::new(Self {
            window,
            main_box,
            css_provider,
            config: RefCell::new(config),
            hide_deadline: RefCell::new(None),
            slide_phase: RefCell::new(initial_phase),
            slide_start: RefCell::new(None),
            slide_progress: RefCell::new(initial_progress),
            is_kde,
            is_windows,
            hover_anims: RefCell::new(Vec::new()),
            secondary: RefCell::new(None),
        });

        app.setup_window_events();
        app.setup_auto_hide_watcher();
        app.setup_slide_animator();
        app.setup_hover_zoom_animator();
        app.apply_css();
        app.sync_secondary_window();
        app.render();
        app.render_secondary();
        app
    }

    fn is_secondary_hidden(&self) -> bool {
        self.config
            .try_borrow()
            .ok()
            .and_then(|c| c.secondary_bar.as_ref().map(|s| s.hidden))
            .unwrap_or(false)
    }

    fn set_secondary_hidden(self: &Rc<Self>, hidden: bool) {
        let mut changed = false;
        if let Ok(mut cfg) = self.config.try_borrow_mut()
            && let Some(ref mut sec) = cfg.secondary_bar
        {
            sec.hidden = hidden;
            save_config(&cfg);
            changed = true;
        }
        if !changed {
            return;
        }

        if hidden {
            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                if let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut() {
                    *dl = None;
                }
                if let Ok(mut st) = sec_win.slide_start.try_borrow_mut() {
                    *st = None;
                }
                if let Ok(mut p) = sec_win.slide_progress.try_borrow_mut() {
                    *p = 0.0;
                }
                if let Ok(mut ph) = sec_win.slide_phase.try_borrow_mut() {
                    *ph = SlidePhase::IdleHidden;
                }
                sec_win.window.hide();
            }
        } else {
            let auto_hide_now = self
                .config
                .try_borrow()
                .ok()
                .map(|c| c.auto_hide)
                .unwrap_or(false);
            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                if let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut() {
                    *dl = None;
                }
                if let Ok(mut st) = sec_win.slide_start.try_borrow_mut() {
                    *st = None;
                }
                if !auto_hide_now {
                    if let Ok(mut p) = sec_win.slide_progress.try_borrow_mut() {
                        *p = 1.0;
                    }
                    if let Ok(mut ph) = sec_win.slide_phase.try_borrow_mut() {
                        *ph = SlidePhase::IdleVisible;
                    }
                } else {
                    if let Ok(mut p) = sec_win.slide_progress.try_borrow_mut() {
                        *p = 0.0;
                    }
                    if let Ok(mut ph) = sec_win.slide_phase.try_borrow_mut() {
                        *ph = SlidePhase::IdleHidden;
                    }
                }
            }
            self.render_secondary();
            if !auto_hide_now
                && let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                sec_win.window.show_all();
            }
        }
    }

    fn toggle_secondary_position(self: &Rc<Self>) {
        let mut updated = false;
        if let Ok(mut cfg) = self.config.try_borrow_mut() {
            let primary_pos = cfg.position.clone();
            if let Some(ref mut sec) = cfg.secondary_bar
                && let Some(next_pos) = next_non_overlapping_position(&primary_pos, &sec.position)
            {
                sec.position = next_pos;
                save_config(&cfg);
                updated = true;
            }
        }
        if updated {
            self.render_secondary();
            if !self.is_secondary_hidden() {
                let auto_hide_now = self
                    .config
                    .try_borrow()
                    .ok()
                    .map(|c| c.auto_hide)
                    .unwrap_or(false);
                if !auto_hide_now
                    && let Ok(sec_opt) = self.secondary.try_borrow()
                    && let Some(ref sec_win) = *sec_opt
                {
                    sec_win.window.show_all();
                }
            }
        }
    }

    fn force_visible_state(&self) {
        if let Ok(mut dl) = self.hide_deadline.try_borrow_mut() {
            *dl = None;
        }
        if let Ok(mut st) = self.slide_start.try_borrow_mut() {
            *st = None;
        }
        if let Ok(mut p) = self.slide_progress.try_borrow_mut() {
            *p = 1.0;
        }
        if let Ok(mut ph) = self.slide_phase.try_borrow_mut() {
            *ph = SlidePhase::IdleVisible;
        }
        self.update_layout();
        self.window.show_all();

        if self.is_secondary_hidden() {
            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                sec_win.window.hide();
            }
            return;
        }

        if let Ok(sec_opt) = self.secondary.try_borrow()
            && let Some(ref sec_win) = *sec_opt
        {
            if let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut() {
                *dl = None;
            }
            if let Ok(mut st) = sec_win.slide_start.try_borrow_mut() {
                *st = None;
            }
            if let Ok(mut p) = sec_win.slide_progress.try_borrow_mut() {
                *p = 1.0;
            }
            if let Ok(mut ph) = sec_win.slide_phase.try_borrow_mut() {
                *ph = SlidePhase::IdleVisible;
            }
        }
        self.update_secondary_layout();
        if let Ok(sec_opt) = self.secondary.try_borrow()
            && let Some(ref sec_win) = *sec_opt
        {
            sec_win.window.show_all();
        }
    }

    fn sync_secondary_window(self: &Rc<Self>) {
        let sec_exists = self
            .config
            .try_borrow()
            .ok()
            .and_then(|c| c.secondary_bar.as_ref().map(|_| true))
            .unwrap_or(false);

        if !sec_exists {
            if let Ok(mut sec_opt) = self.secondary.try_borrow_mut()
                && let Some(sec_win) = sec_opt.take()
            {
                unsafe {
                    sec_win.window.destroy();
                }
            }
            return;
        }

        let needs_create = self
            .secondary
            .try_borrow()
            .ok()
            .map(|s| s.is_none())
            .unwrap_or(false);

        if needs_create {
            let primary_auto_hide = self
                .config
                .try_borrow()
                .ok()
                .map(|c| c.auto_hide)
                .unwrap_or(false);

            let win = gtk::Window::new(gtk::WindowType::Toplevel);
            win.set_title("Dock Secundario");
            Self::configure_dock_window_hints(&win, self.is_kde, self.is_windows);

            let mbox = gtk::Box::new(gtk::Orientation::Vertical, 6);
            mbox.set_margin_top(6);
            mbox.set_margin_bottom(6);
            mbox.set_margin_start(6);
            mbox.set_margin_end(6);
            win.add(&mbox);

            let ext_targets = vec![gtk::TargetEntry::new(
                "text/uri-list",
                gtk::TargetFlags::OTHER_APP,
                1,
            )];
            win.drag_dest_set(gtk::DestDefaults::ALL, &ext_targets, gdk::DragAction::COPY);

            {
                let app_weak = Rc::downgrade(self);
                win.connect_drag_data_received(move |_, drag_ctx, _, _, selection, info, time| {
                    if info != 1 {
                        return;
                    }
                    if let Some(app) = app_weak.upgrade() {
                        let uris = selection.uris();
                        let mut changed = false;
                        if let Ok(mut cfg) = app.config.try_borrow_mut()
                            && let Some(ref mut sec) = cfg.secondary_bar
                        {
                            for uri in uris {
                                let gfile = gio::File::for_uri(uri.as_str());
                                if let Some(path) = gfile.path() {
                                    if path.is_dir() {
                                        if let Some(folder_item) = create_folder_item(&path) {
                                            sec.apps.push(folder_item);
                                            changed = true;
                                        }
                                    } else if path.exists() {
                                        sec.apps.push(parse_desktop_file(&path));
                                        changed = true;
                                    }
                                }
                            }
                            if changed {
                                save_config(&cfg);
                            }
                        }
                        if changed {
                            app.render_secondary();
                        }
                    }
                    drag_ctx.drag_finish(true, false, time);
                });
            }

            {
                let app_weak = Rc::downgrade(self);
                win.connect_button_press_event(move |_, event| {
                    if event.button() == 3 {
                        if let Some(app) = app_weak.upgrade() {
                            app.popup_secondary_bar_menu(event);
                        }
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
            }

            let sec_struct = SecondaryBarWindow {
                window: win,
                main_box: mbox,
                hide_deadline: RefCell::new(None),
                slide_phase: RefCell::new(if primary_auto_hide {
                    SlidePhase::IdleHidden
                } else {
                    SlidePhase::IdleVisible
                }),
                slide_start: RefCell::new(None),
                slide_progress: RefCell::new(if primary_auto_hide { 0.0 } else { 1.0 }),
                hover_anims: RefCell::new(Vec::new()),
            };

            if let Ok(mut sec_opt) = self.secondary.try_borrow_mut() {
                *sec_opt = Some(sec_struct);
            }
        }
    }

    fn create_secondary_bar(self: &Rc<Self>) {
        let primary_pos = self
            .config
            .try_borrow()
            .ok()
            .map(|c| c.position.clone())
            .unwrap_or_else(|| "left".to_string());

        let allowed = available_secondary_positions(&primary_pos);
        if allowed.is_empty() {
            return;
        }

        let Some(chosen_pos) = show_secondary_bar_position_dialog(&self.window, &primary_pos)
        else {
            return;
        };

        let safe_pos = if chosen_pos == primary_pos {
            allowed[0].to_string()
        } else {
            chosen_pos
        };

        if let Ok(mut cfg) = self.config.try_borrow_mut() {
            cfg.secondary_bar = Some(SecondaryBarConfig {
                position: safe_pos,
                auto_hide: cfg.auto_hide,
                hide_delay_secs: cfg.hide_delay_secs,
                hidden: false,
                apps: Vec::new(),
            });
            save_config(&cfg);
        }

        self.sync_secondary_window();
        self.render_secondary();
    }

    fn delete_secondary_bar(self: &Rc<Self>) {
        if let Ok(mut cfg) = self.config.try_borrow_mut() {
            cfg.secondary_bar = None;
            save_config(&cfg);
        }
        self.sync_secondary_window();
    }

    fn setup_hover_zoom_animator(self: &Rc<Self>) {
        let app_weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
            let Some(app) = app_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };

            let mut items: Vec<Rc<RefCell<HoverIconAnim>>> = app
                .hover_anims
                .try_borrow()
                .map(|v| v.clone())
                .unwrap_or_default();

            if !app.is_secondary_hidden()
                && let Ok(sec_opt) = app.secondary.try_borrow()
                && let Some(ref sec) = *sec_opt
                && let Ok(sec_items) = sec.hover_anims.try_borrow()
            {
                items.extend(sec_items.iter().cloned());
            }

            let now = Instant::now();

            for anim_rc in items {
                let Ok(mut anim) = anim_rc.try_borrow_mut() else {
                    continue;
                };
                if anim.dir == ZoomDir::Idle {
                    continue;
                }

                let Some(start) = anim.start_time else {
                    anim.dir = ZoomDir::Idle;
                    continue;
                };

                let elapsed_ms = now.saturating_duration_since(start).as_secs_f64() * 1000.0;
                let raw_t = (elapsed_ms / HOVER_ZOOM_DURATION_MS).clamp(0.0, 1.0);
                let eased_t = 1.0 - (1.0 - raw_t).powi(2);

                let next_scale =
                    anim.start_scale + (anim.target_scale - anim.start_scale) * eased_t;
                anim.current_scale = next_scale;

                if let Some(ref base_pb) = anim.base_pixbuf {
                    let target_px = ((anim.base_size as f64) * next_scale).round().max(1.0) as i32;
                    if let Some(scaled) =
                        base_pb.scale_simple(target_px, target_px, InterpType::Bilinear)
                    {
                        anim.image.set_from_pixbuf(Some(&scaled));
                    }
                }

                if raw_t >= 1.0 {
                    anim.current_scale = anim.target_scale;
                    anim.start_time = None;
                    anim.dir = ZoomDir::Idle;
                }
            }

            glib::ControlFlow::Continue
        });
    }

    fn trigger_hover_zoom(anim_rc: &Rc<RefCell<HoverIconAnim>>, zoom_in: bool, enabled: bool) {
        let Ok(mut anim) = anim_rc.try_borrow_mut() else {
            return;
        };

        let desired_target = if zoom_in && enabled {
            anim.zoom_factor
        } else {
            1.0
        };

        if (anim.current_scale - desired_target).abs() < 1e-4 && anim.dir == ZoomDir::Idle {
            return;
        }

        anim.start_scale = anim.current_scale;
        anim.target_scale = desired_target;
        anim.start_time = Some(Instant::now());
        anim.dir = if desired_target >= anim.start_scale {
            ZoomDir::ZoomingIn
        } else {
            ZoomDir::ZoomingOut
        };
    }

    fn compute_positions(
        pos: &str,
        thickness: i32,
        length: i32,
        geom: gdk::Rectangle,
        progress: f64,
    ) -> ((i32, i32), (i32, i32)) {
        let p = progress.clamp(0.0, 1.0);
        let gx = geom.x();
        let gy = geom.y();
        let sw = geom.width();
        let sh = geom.height();

        let edge_peek = 2;

        match pos {
            "left" => {
                let visible_x = gx;
                let hidden_x = gx - thickness + edge_peek;
                let x = hidden_x as f64 + (visible_x - hidden_x) as f64 * p;
                let y = gy + (sh - length) / 2;
                ((visible_x, y), (x.round() as i32, y))
            }
            "right" => {
                let visible_x = gx + sw - thickness;
                let hidden_x = gx + sw - edge_peek;
                let x = hidden_x as f64 + (visible_x - hidden_x) as f64 * p;
                let y = gy + (sh - length) / 2;
                ((visible_x, y), (x.round() as i32, y))
            }
            "top" => {
                let visible_y = gy;
                let hidden_y = gy - thickness + edge_peek;
                let x = gx + (sw - length) / 2;
                let y = hidden_y as f64 + (visible_y - hidden_y) as f64 * p;
                ((x, visible_y), (x, y.round() as i32))
            }
            _ => {
                let visible_y = gy + sh - thickness;
                let hidden_y = gy + sh - edge_peek;
                let x = gx + (sw - length) / 2;
                let y = hidden_y as f64 + (visible_y - hidden_y) as f64 * p;
                ((x, visible_y), (x, y.round() as i32))
            }
        }
    }

    fn start_slide_in(&self) {
        let now = Instant::now();
        let current_p = self.slide_progress.try_borrow().map(|v| *v).unwrap_or(0.0);
        let remaining_frac = (1.0 - current_p).clamp(0.0, 1.0);
        let elapsed_equivalent_ms = (1.0 - remaining_frac) * ANIM_DURATION_MS;

        if let Ok(mut start) = self.slide_start.try_borrow_mut() {
            *start =
                Some(now - std::time::Duration::from_millis(elapsed_equivalent_ms.round() as u64));
        }
        if let Ok(mut phase) = self.slide_phase.try_borrow_mut() {
            *phase = SlidePhase::SlidingIn;
        }
        if !self.window.is_visible() {
            self.window.show_all();
        }
        self.apply_animated_position();
    }

    fn start_slide_out(&self) {
        let now = Instant::now();
        let current_p = self.slide_progress.try_borrow().map(|v| *v).unwrap_or(1.0);
        let remaining_frac = current_p.clamp(0.0, 1.0);
        let elapsed_equivalent_ms = (1.0 - remaining_frac) * ANIM_DURATION_MS;

        if let Ok(mut start) = self.slide_start.try_borrow_mut() {
            *start =
                Some(now - std::time::Duration::from_millis(elapsed_equivalent_ms.round() as u64));
        }
        if let Ok(mut phase) = self.slide_phase.try_borrow_mut() {
            *phase = SlidePhase::SlidingOut;
        }
        if !self.window.is_visible() {
            self.window.show_all();
        }
        self.apply_animated_position();
    }

    fn start_secondary_slide_in(&self) {
        if self.is_secondary_hidden() {
            return;
        }

        let Ok(sec_opt) = self.secondary.try_borrow() else {
            return;
        };
        let Some(ref sec) = *sec_opt else {
            return;
        };

        let now = Instant::now();
        let current_p = sec.slide_progress.try_borrow().map(|v| *v).unwrap_or(0.0);
        let remaining_frac = (1.0 - current_p).clamp(0.0, 1.0);
        let elapsed_equivalent_ms = (1.0 - remaining_frac) * ANIM_DURATION_MS;

        if let Ok(mut start) = sec.slide_start.try_borrow_mut() {
            *start =
                Some(now - std::time::Duration::from_millis(elapsed_equivalent_ms.round() as u64));
        }
        if let Ok(mut phase) = sec.slide_phase.try_borrow_mut() {
            *phase = SlidePhase::SlidingIn;
        }
        if !sec.window.is_visible() {
            sec.window.show_all();
        }
        drop(sec_opt);
        self.apply_secondary_animated_position();
    }

    fn start_secondary_slide_out(&self) {
        let Ok(sec_opt) = self.secondary.try_borrow() else {
            return;
        };
        let Some(ref sec) = *sec_opt else {
            return;
        };

        let now = Instant::now();
        let current_p = sec.slide_progress.try_borrow().map(|v| *v).unwrap_or(1.0);
        let remaining_frac = current_p.clamp(0.0, 1.0);
        let elapsed_equivalent_ms = (1.0 - remaining_frac) * ANIM_DURATION_MS;

        if let Ok(mut start) = sec.slide_start.try_borrow_mut() {
            *start =
                Some(now - std::time::Duration::from_millis(elapsed_equivalent_ms.round() as u64));
        }
        if let Ok(mut phase) = sec.slide_phase.try_borrow_mut() {
            *phase = SlidePhase::SlidingOut;
        }
        if !sec.window.is_visible() {
            sec.window.show_all();
        }
        drop(sec_opt);
        self.apply_secondary_animated_position();
    }

    fn apply_animated_position(&self) {
        let (pos, thickness, icon_sz, apps_len, show_add_btn) = {
            let Ok(cfg) = self.config.try_borrow() else {
                return;
            };
            (
                cfg.position.clone(),
                cfg.bar_thickness,
                cfg.icon_size,
                cfg.apps.len(),
                cfg.show_add_button,
            )
        };

        let progress = self.slide_progress.try_borrow().map(|v| *v).unwrap_or(1.0);
        let extra_slot = if show_add_btn { 1 } else { 0 };
        let count = (apps_len + extra_slot).max(1) as i32;
        let dynamic_length = (count * (icon_sz + 16)) + 24;

        let display = match gdk::Display::default() {
            Some(d) => d,
            None => return,
        };
        let monitor = display.primary_monitor().or_else(|| display.monitor(0));
        let geom = match monitor {
            Some(m) => m.geometry(),
            None => return,
        };

        let is_vertical = matches!(pos.as_str(), "left" | "right");
        let length = if is_vertical {
            dynamic_length.min(geom.height() - 40)
        } else {
            dynamic_length.min(geom.width() - 40)
        };

        let (_, (ax, ay)) = Self::compute_positions(&pos, thickness, length, geom, progress);
        self.window.move_(ax, ay);
        display.flush();
    }

    fn apply_secondary_animated_position(&self) {
        if self.is_secondary_hidden() {
            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec) = *sec_opt
            {
                sec.window.hide();
            }
            return;
        }

        let (pos, thickness, icon_sz, apps_len, show_add_btn) = {
            let Ok(cfg) = self.config.try_borrow() else {
                return;
            };
            let Some(ref sec) = cfg.secondary_bar else {
                return;
            };
            (
                sec.position.clone(),
                cfg.bar_thickness,
                cfg.icon_size,
                sec.apps.len(),
                cfg.show_add_button,
            )
        };

        let progress = self
            .secondary
            .try_borrow()
            .ok()
            .and_then(|s| {
                s.as_ref()
                    .and_then(|w| w.slide_progress.try_borrow().ok().map(|v| *v))
            })
            .unwrap_or(1.0);

        let extra_slot = if show_add_btn { 1 } else { 0 };
        let count = (apps_len + extra_slot).max(1) as i32;
        let dynamic_length = (count * (icon_sz + 16)) + 24;

        let display = match gdk::Display::default() {
            Some(d) => d,
            None => return,
        };
        let monitor = display.primary_monitor().or_else(|| display.monitor(0));
        let geom = match monitor {
            Some(m) => m.geometry(),
            None => return,
        };

        let is_vertical = matches!(pos.as_str(), "left" | "right");
        let length = if is_vertical {
            dynamic_length.min(geom.height() - 40)
        } else {
            dynamic_length.min(geom.width() - 40)
        };

        let (_, (ax, ay)) = Self::compute_positions(&pos, thickness, length, geom, progress);
        if let Ok(sec_opt) = self.secondary.try_borrow()
            && let Some(ref sec) = *sec_opt
        {
            sec.window.move_(ax, ay);
            display.flush();
        }
    }

    fn setup_slide_animator(self: &Rc<Self>) {
        let app_weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(16), move || {
            let Some(app) = app_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };

            let now = Instant::now();

            let phase = app
                .slide_phase
                .try_borrow()
                .map(|p| *p)
                .unwrap_or(SlidePhase::IdleVisible);

            if matches!(phase, SlidePhase::SlidingIn | SlidePhase::SlidingOut)
                && let Some(start) = app.slide_start.try_borrow().ok().and_then(|s| *s)
            {
                let elapsed_ms = now.saturating_duration_since(start).as_secs_f64() * 1000.0;
                let raw_t = (elapsed_ms / ANIM_DURATION_MS).clamp(0.0, 1.0);
                let eased_t = 1.0 - (1.0 - raw_t).powi(2);
                let finished = raw_t >= 1.0;

                match phase {
                    SlidePhase::SlidingIn => {
                        let next_p = if finished { 1.0 } else { eased_t };
                        if let Ok(mut p) = app.slide_progress.try_borrow_mut() {
                            *p = next_p;
                        }
                        app.apply_animated_position();
                        if finished {
                            if let Ok(mut ph) = app.slide_phase.try_borrow_mut() {
                                *ph = SlidePhase::IdleVisible;
                            }
                            if let Ok(mut st) = app.slide_start.try_borrow_mut() {
                                *st = None;
                            }
                        }
                    }
                    SlidePhase::SlidingOut => {
                        let next_p = if finished { 0.0 } else { 1.0 - eased_t };
                        if let Ok(mut p) = app.slide_progress.try_borrow_mut() {
                            *p = next_p;
                        }
                        app.apply_animated_position();
                        if finished {
                            if let Ok(mut ph) = app.slide_phase.try_borrow_mut() {
                                *ph = SlidePhase::IdleHidden;
                            }
                            if let Ok(mut st) = app.slide_start.try_borrow_mut() {
                                *st = None;
                            }
                            app.window.hide();
                        }
                    }
                    _ => {}
                }
            }

            if app.is_secondary_hidden() {
                if let Ok(sec_opt) = app.secondary.try_borrow()
                    && let Some(ref sec) = *sec_opt
                {
                    sec.window.hide();
                }
            } else {
                let sec_state = app.secondary.try_borrow().ok().and_then(|s| {
                    s.as_ref().map(|w| {
                        let ph = w
                            .slide_phase
                            .try_borrow()
                            .map(|p| *p)
                            .unwrap_or(SlidePhase::IdleVisible);
                        let st = w.slide_start.try_borrow().ok().and_then(|x| *x);
                        (ph, st)
                    })
                });

                if let Some((sec_phase, Some(sec_start))) = sec_state
                    && matches!(sec_phase, SlidePhase::SlidingIn | SlidePhase::SlidingOut)
                {
                    let elapsed_ms =
                        now.saturating_duration_since(sec_start).as_secs_f64() * 1000.0;
                    let raw_t = (elapsed_ms / ANIM_DURATION_MS).clamp(0.0, 1.0);
                    let eased_t = 1.0 - (1.0 - raw_t).powi(2);
                    let finished = raw_t >= 1.0;

                    match sec_phase {
                        SlidePhase::SlidingIn => {
                            let next_p = if finished { 1.0 } else { eased_t };
                            if let Ok(sec_opt) = app.secondary.try_borrow()
                                && let Some(ref sec) = *sec_opt
                                && let Ok(mut p) = sec.slide_progress.try_borrow_mut()
                            {
                                *p = next_p;
                            }
                            app.apply_secondary_animated_position();
                            if finished
                                && let Ok(sec_opt) = app.secondary.try_borrow()
                                && let Some(ref sec) = *sec_opt
                            {
                                if let Ok(mut ph) = sec.slide_phase.try_borrow_mut() {
                                    *ph = SlidePhase::IdleVisible;
                                }
                                if let Ok(mut st) = sec.slide_start.try_borrow_mut() {
                                    *st = None;
                                }
                            }
                        }
                        SlidePhase::SlidingOut => {
                            let next_p = if finished { 0.0 } else { 1.0 - eased_t };
                            if let Ok(sec_opt) = app.secondary.try_borrow()
                                && let Some(ref sec) = *sec_opt
                                && let Ok(mut p) = sec.slide_progress.try_borrow_mut()
                            {
                                *p = next_p;
                            }
                            app.apply_secondary_animated_position();
                            if finished
                                && let Ok(sec_opt) = app.secondary.try_borrow()
                                && let Some(ref sec) = *sec_opt
                            {
                                if let Ok(mut ph) = sec.slide_phase.try_borrow_mut() {
                                    *ph = SlidePhase::IdleHidden;
                                }
                                if let Ok(mut st) = sec.slide_start.try_borrow_mut() {
                                    *st = None;
                                }
                                sec.window.hide();
                            }
                        }
                        _ => {}
                    }
                }
            }

            glib::ControlFlow::Continue
        });
    }

    fn setup_auto_hide_watcher(self: &Rc<Self>) {
        let app_weak = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(120), move || {
            let Some(app) = app_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };

            let (auto_hide, hide_delay_secs, edge_margin, pos, sec_cfg) = {
                let Ok(cfg) = app.config.try_borrow() else {
                    return glib::ControlFlow::Continue;
                };
                (
                    cfg.auto_hide,
                    cfg.hide_delay_secs.clamp(0, 3) as u64,
                    cfg.edge_margin.clamp(0, 100),
                    cfg.position.clone(),
                    cfg.secondary_bar.clone(),
                )
            };

            if !auto_hide {
                let current_p = app.slide_progress.try_borrow().map(|v| *v).unwrap_or(1.0);
                let current_phase = app
                    .slide_phase
                    .try_borrow()
                    .map(|ph| *ph)
                    .unwrap_or(SlidePhase::IdleVisible);
                if (current_p - 1.0).abs() > f64::EPSILON
                    || current_phase != SlidePhase::IdleVisible
                    || !app.window.is_visible()
                {
                    app.force_visible_state();
                }
            } else if let Some(display) = gdk::Display::default()
                && let Some(seat) = display.default_seat()
                && let Some(pointer) = seat.pointer()
            {
                let (_, px, py) = pointer.position();
                let monitor = display
                    .monitor_at_point(px, py)
                    .or_else(|| display.primary_monitor())
                    .or_else(|| display.monitor(0));

                if let Some(geom) = monitor.map(|m| m.geometry()) {
                    let near_edge = match pos.as_str() {
                        "left" => px >= geom.x() && px <= geom.x() + edge_margin,
                        "right" => {
                            px <= geom.x() + geom.width()
                                && px >= geom.x() + geom.width() - edge_margin
                        }
                        "top" => py >= geom.y() && py <= geom.y() + edge_margin,
                        _ => {
                            py <= geom.y() + geom.height()
                                && py >= geom.y() + geom.height() - edge_margin
                        }
                    };

                    let mut inside_dock = false;
                    if app.window.is_visible() {
                        let (wx, wy) = app.window.position();
                        let (ww, wh) = app.window.size();
                        let pad = 12;
                        inside_dock = px >= wx - pad
                            && px <= wx + ww + pad
                            && py >= wy - pad
                            && py <= wy + wh + pad;
                    }

                    let should_keep_open = near_edge || inside_dock;
                    let current_phase = app
                        .slide_phase
                        .try_borrow()
                        .map(|ph| *ph)
                        .unwrap_or(SlidePhase::IdleVisible);

                    if should_keep_open {
                        if let Ok(mut deadline) = app.hide_deadline.try_borrow_mut() {
                            *deadline = None;
                        }
                        if matches!(
                            current_phase,
                            SlidePhase::IdleHidden | SlidePhase::SlidingOut
                        ) {
                            app.start_slide_in();
                        }
                    } else if hide_delay_secs == 0 {
                        if let Ok(mut deadline) = app.hide_deadline.try_borrow_mut() {
                            *deadline = None;
                        }
                        if matches!(
                            current_phase,
                            SlidePhase::IdleVisible | SlidePhase::SlidingIn
                        ) {
                            app.start_slide_out();
                        }
                    } else {
                        let now = Instant::now();
                        let expired = {
                            let Ok(mut deadline_guard) = app.hide_deadline.try_borrow_mut() else {
                                return glib::ControlFlow::Continue;
                            };
                            match *deadline_guard {
                                Some(target) => now >= target,
                                None => {
                                    if matches!(
                                        current_phase,
                                        SlidePhase::IdleVisible | SlidePhase::SlidingIn
                                    ) {
                                        *deadline_guard = Some(
                                            now + std::time::Duration::from_secs(hide_delay_secs),
                                        );
                                    }
                                    false
                                }
                            }
                        };

                        if expired {
                            if let Ok(mut deadline_guard) = app.hide_deadline.try_borrow_mut() {
                                *deadline_guard = None;
                            }
                            if matches!(
                                current_phase,
                                SlidePhase::IdleVisible | SlidePhase::SlidingIn
                            ) {
                                app.start_slide_out();
                            }
                        }
                    }
                }
            }

            if let Some(sec) = sec_cfg {
                if sec.hidden {
                    if let Ok(sec_opt) = app.secondary.try_borrow()
                        && let Some(ref sec_win) = *sec_opt
                    {
                        if let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut() {
                            *dl = None;
                        }
                        if let Ok(mut st) = sec_win.slide_start.try_borrow_mut() {
                            *st = None;
                        }
                        if let Ok(mut p) = sec_win.slide_progress.try_borrow_mut() {
                            *p = 0.0;
                        }
                        if let Ok(mut ph) = sec_win.slide_phase.try_borrow_mut() {
                            *ph = SlidePhase::IdleHidden;
                        }
                        if sec_win.window.is_visible() {
                            sec_win.window.hide();
                        }
                    }
                } else if let Some(display) = gdk::Display::default()
                    && let Some(seat) = display.default_seat()
                    && let Some(pointer) = seat.pointer()
                {
                    if !auto_hide {
                        if let Ok(sec_opt) = app.secondary.try_borrow()
                            && let Some(ref sec_win) = *sec_opt
                        {
                            if let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut() {
                                *dl = None;
                            }
                            if let Ok(mut st) = sec_win.slide_start.try_borrow_mut() {
                                *st = None;
                            }
                            let cp = sec_win
                                .slide_progress
                                .try_borrow()
                                .map(|v| *v)
                                .unwrap_or(1.0);
                            let cph = sec_win
                                .slide_phase
                                .try_borrow()
                                .map(|p| *p)
                                .unwrap_or(SlidePhase::IdleVisible);
                            if (cp - 1.0).abs() > f64::EPSILON
                                || cph != SlidePhase::IdleVisible
                                || !sec_win.window.is_visible()
                            {
                                if let Ok(mut p) = sec_win.slide_progress.try_borrow_mut() {
                                    *p = 1.0;
                                }
                                if let Ok(mut ph) = sec_win.slide_phase.try_borrow_mut() {
                                    *ph = SlidePhase::IdleVisible;
                                }
                                drop(sec_opt);
                                app.update_secondary_layout();
                                if let Ok(sec_opt2) = app.secondary.try_borrow()
                                    && let Some(ref sec_win2) = *sec_opt2
                                {
                                    sec_win2.window.show_all();
                                }
                            }
                        }
                    } else {
                        let (_, px, py) = pointer.position();
                        let monitor = display
                            .monitor_at_point(px, py)
                            .or_else(|| display.primary_monitor())
                            .or_else(|| display.monitor(0));
                        if let Some(geom) = monitor.map(|m| m.geometry()) {
                            let near_edge = match sec.position.as_str() {
                                "left" => px >= geom.x() && px <= geom.x() + edge_margin,
                                "right" => {
                                    px <= geom.x() + geom.width()
                                        && px >= geom.x() + geom.width() - edge_margin
                                }
                                "top" => py >= geom.y() && py <= geom.y() + edge_margin,
                                _ => {
                                    py <= geom.y() + geom.height()
                                        && py >= geom.y() + geom.height() - edge_margin
                                }
                            };

                            let mut inside_sec = false;
                            let mut cph = SlidePhase::IdleVisible;
                            if let Ok(sec_opt) = app.secondary.try_borrow()
                                && let Some(ref sec_win) = *sec_opt
                            {
                                cph = sec_win
                                    .slide_phase
                                    .try_borrow()
                                    .map(|p| *p)
                                    .unwrap_or(SlidePhase::IdleVisible);
                                if sec_win.window.is_visible() {
                                    let (wx, wy) = sec_win.window.position();
                                    let (ww, wh) = sec_win.window.size();
                                    let pad = 12;
                                    inside_sec = px >= wx - pad
                                        && px <= wx + ww + pad
                                        && py >= wy - pad
                                        && py <= wy + wh + pad;
                                }
                            }

                            let should_keep_open = near_edge || inside_sec;
                            if should_keep_open {
                                if let Ok(sec_opt) = app.secondary.try_borrow()
                                    && let Some(ref sec_win) = *sec_opt
                                    && let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut()
                                {
                                    *dl = None;
                                }
                                if matches!(cph, SlidePhase::IdleHidden | SlidePhase::SlidingOut) {
                                    app.start_secondary_slide_in();
                                }
                            } else if hide_delay_secs == 0 {
                                if let Ok(sec_opt) = app.secondary.try_borrow()
                                    && let Some(ref sec_win) = *sec_opt
                                    && let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut()
                                {
                                    *dl = None;
                                }
                                if matches!(cph, SlidePhase::IdleVisible | SlidePhase::SlidingIn) {
                                    app.start_secondary_slide_out();
                                }
                            } else {
                                let now = Instant::now();
                                let expired = app
                                    .secondary
                                    .try_borrow()
                                    .ok()
                                    .and_then(|s| {
                                        s.as_ref().and_then(|w| {
                                            w.hide_deadline.try_borrow_mut().ok().map(|mut dl| {
                                                match *dl {
                                                    Some(target) => now >= target,
                                                    None => {
                                                        if matches!(
                                                            cph,
                                                            SlidePhase::IdleVisible
                                                                | SlidePhase::SlidingIn
                                                        ) {
                                                            *dl = Some(
                                                                now + std::time::Duration::from_secs(
                                                                    hide_delay_secs,
                                                                ),
                                                            );
                                                        }
                                                        false
                                                    }
                                                }
                                            })
                                        })
                                    })
                                    .unwrap_or(false);

                                if expired {
                                    if let Ok(sec_opt) = app.secondary.try_borrow()
                                        && let Some(ref sec_win) = *sec_opt
                                        && let Ok(mut dl) = sec_win.hide_deadline.try_borrow_mut()
                                    {
                                        *dl = None;
                                    }
                                    if matches!(
                                        cph,
                                        SlidePhase::IdleVisible | SlidePhase::SlidingIn
                                    ) {
                                        app.start_secondary_slide_out();
                                    }
                                }
                            }
                        }
                    }
                }
            }

            glib::ControlFlow::Continue
        });
    }

    pub fn apply_css(&self) {
        let Ok(cfg) = self.config.try_borrow() else {
            return;
        };
        let alpha = (cfg.opacity.clamp(10, 100) as f64) / 100.0;
        let css = format!(
            r#"
            window {{
                background-color: rgba(25, 25, 25, {alpha:.2});
                border-radius: 12px;
            }}
            button {{
                background: transparent;
                border: none;
                padding: 4px;
                border-radius: 8px;
                transition: background-color 120ms ease;
            }}
            button:hover {{
                background-color: rgba(255, 255, 255, 0.20);
            }}
            .item-label {{
                font-size: 10px;
                color: #eeeeee;
            }}
            .count-pill {{
                background-color: rgba(0, 0, 0, 0.78);
                color: #ffffff;
                font-size: 9px;
                font-weight: bold;
                border-radius: 6px;
                padding: 1px 4px;
            }}
            .drop-before-v {{
                border-top: 2px solid #4da6ff;
            }}
            .drop-after-v {{
                border-bottom: 2px solid #4da6ff;
            }}
            .drop-before-h {{
                border-left: 2px solid #4da6ff;
            }}
            .drop-after-h {{
                border-right: 2px solid #4da6ff;
            }}
            "#
        );
        let _ = self.css_provider.load_from_data(css.as_bytes());
    }

    fn setup_window_events(self: &Rc<Self>) {
        let ext_targets = vec![gtk::TargetEntry::new(
            "text/uri-list",
            gtk::TargetFlags::OTHER_APP,
            1,
        )];
        self.window
            .drag_dest_set(gtk::DestDefaults::ALL, &ext_targets, gdk::DragAction::COPY);

        {
            let app_weak = Rc::downgrade(self);
            self.window.connect_drag_data_received(
                move |_, drag_ctx, _, _, selection, info, time| {
                    if info != 1 {
                        return;
                    }
                    if let Some(app) = app_weak.upgrade() {
                        let uris = selection.uris();
                        let mut changed = false;
                        if let Ok(mut cfg) = app.config.try_borrow_mut() {
                            for uri in uris {
                                let gfile = gio::File::for_uri(uri.as_str());
                                if let Some(path) = gfile.path() {
                                    if path.is_dir() {
                                        if let Some(folder_item) = create_folder_item(&path) {
                                            cfg.apps.push(folder_item);
                                            changed = true;
                                        }
                                    } else if path.exists() {
                                        cfg.apps.push(parse_desktop_file(&path));
                                        changed = true;
                                    }
                                }
                            }
                            if changed {
                                save_config(&cfg);
                            }
                        }
                        if changed {
                            app.render();
                        }
                    }
                    drag_ctx.drag_finish(true, false, time);
                },
            );
        }

        {
            let app_weak = Rc::downgrade(self);
            self.window.connect_button_press_event(move |_, event| {
                if event.button() == 3 {
                    if let Some(app) = app_weak.upgrade() {
                        app.popup_dock_menu(event);
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
    }

    fn popup_dock_menu(self: &Rc<Self>, event: &gdk::EventButton) {
        let menu = gtk::Menu::new();

        let item_add_folder = gtk::MenuItem::with_label("Agregar carpeta...");
        {
            let app_weak = Rc::downgrade(self);
            item_add_folder.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    app.prompt_add_folder(false);
                }
            });
        }

        let item_add_app = gtk::MenuItem::with_label("Agregar aplicación...");
        {
            let app_weak = Rc::downgrade(self);
            item_add_app.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade()
                    && let Some(new_item) = show_app_picker_dialog(&app.window)
                {
                    if let Ok(mut cfg) = app.config.try_borrow_mut() {
                        cfg.apps.push(new_item);
                        save_config(&cfg);
                    }
                    app.render();
                }
            });
        }

        let sec_info = self.config.try_borrow().ok().and_then(|c| {
            c.secondary_bar.as_ref().map(|s| {
                let next_pos = next_non_overlapping_position(&c.position, &s.position);
                (s.hidden, next_pos)
            })
        });

        let item_secondary = match sec_info {
            Some((is_hidden, next_pos_opt)) => {
                let parent_item = gtk::MenuItem::with_label("Barra Secundaria");
                let sub_menu = gtk::Menu::new();

                let item_hide = gtk::MenuItem::with_label("Ocultar barra");
                item_hide.set_sensitive(!is_hidden);
                {
                    let app_weak = Rc::downgrade(self);
                    item_hide.connect_activate(move |_| {
                        if let Some(app) = app_weak.upgrade() {
                            app.set_secondary_hidden(true);
                        }
                    });
                }

                let item_show = gtk::MenuItem::with_label("Ver barra");
                item_show.set_sensitive(is_hidden);
                {
                    let app_weak = Rc::downgrade(self);
                    item_show.connect_activate(move |_| {
                        if let Some(app) = app_weak.upgrade() {
                            app.set_secondary_hidden(false);
                        }
                    });
                }

                let toggle_label = match next_pos_opt.as_deref() {
                    Some(pos_name) => format!("Alternar posición ({pos_name})"),
                    None => "Alternar posición (bloqueado)".to_string(),
                };
                let item_toggle_pos = gtk::MenuItem::with_label(&toggle_label);
                item_toggle_pos.set_sensitive(next_pos_opt.is_some());
                {
                    let app_weak = Rc::downgrade(self);
                    item_toggle_pos.connect_activate(move |_| {
                        if let Some(app) = app_weak.upgrade() {
                            app.toggle_secondary_position();
                        }
                    });
                }

                let item_delete = gtk::MenuItem::with_label("Borrar barra");
                {
                    let app_weak = Rc::downgrade(self);
                    item_delete.connect_activate(move |_| {
                        if let Some(app) = app_weak.upgrade() {
                            app.delete_secondary_bar();
                        }
                    });
                }

                sub_menu.append(&item_hide);
                sub_menu.append(&item_show);
                sub_menu.append(&item_toggle_pos);
                sub_menu.append(&gtk::SeparatorMenuItem::new());
                sub_menu.append(&item_delete);
                parent_item.set_submenu(Some(&sub_menu));
                parent_item
            }
            None => {
                let m = gtk::MenuItem::with_label("Crear barra secundaria...");
                let app_weak = Rc::downgrade(self);
                m.connect_activate(move |_| {
                    if let Some(app) = app_weak.upgrade() {
                        app.create_secondary_bar();
                    }
                });
                m
            }
        };

        let item_settings = gtk::MenuItem::with_label("Ajustes del Dock");
        {
            let app_weak = Rc::downgrade(self);
            item_settings.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    let mut draft_cfg = {
                        let Ok(cfg) = app.config.try_borrow() else {
                            return;
                        };
                        cfg.clone()
                    };

                    let ok = show_settings_dialog(&app.window, &mut draft_cfg);
                    if ok {
                        let auto_hide_now = draft_cfg.auto_hide;
                        if let Ok(mut cfg) = app.config.try_borrow_mut() {
                            let prev_hidden = cfg
                                .secondary_bar
                                .as_ref()
                                .map(|s| s.hidden)
                                .unwrap_or(false);
                            *cfg = draft_cfg;
                            cfg.edge_margin = cfg.edge_margin.clamp(0, 100);
                            let ah = cfg.auto_hide;
                            let hd = cfg.hide_delay_secs;
                            let primary_pos = cfg.position.clone();
                            if let Some(ref mut sec) = cfg.secondary_bar {
                                sec.auto_hide = ah;
                                sec.hide_delay_secs = hd;
                                sec.hidden = prev_hidden;
                                if sec.position == primary_pos
                                    && let Some(safe_pos) =
                                        next_non_overlapping_position(&primary_pos, &sec.position)
                                {
                                    sec.position = safe_pos;
                                }
                            }
                            save_config(&cfg);
                        }
                        if !auto_hide_now {
                            app.force_visible_state();
                        } else if let Ok(mut deadline) = app.hide_deadline.try_borrow_mut() {
                            *deadline = None;
                        }
                        app.apply_css();
                        app.render();
                        app.render_secondary();
                        if !auto_hide_now {
                            app.force_visible_state();
                        }
                    }
                }
            });
        }

        let item_update = gtk::MenuItem::with_label("Buscar actualizaciones...");
        {
            let app_weak = Rc::downgrade(self);
            item_update.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    let auto_hide_cfg = app
                        .config
                        .try_borrow()
                        .ok()
                        .map(|c| c.auto_hide)
                        .unwrap_or(false);
                    let mut updater = Updater::new(false);
                    updater.set_auto_check(auto_hide_cfg, |_| {});
                    show_updater_dialog(&app.window, &updater);
                }
            });
        }

        let item_quit = gtk::MenuItem::with_label("Salir");
        item_quit.connect_activate(|_| quit_dock_cleanly());

        menu.append(&item_add_folder);
        menu.append(&item_add_app);
        menu.append(&gtk::SeparatorMenuItem::new());
        menu.append(&item_secondary);
        menu.append(&item_settings);
        menu.append(&item_update);
        menu.append(&gtk::SeparatorMenuItem::new());
        menu.append(&item_quit);
        menu.show_all();
        menu.popup_at_pointer(Some(event));
    }

    fn popup_secondary_bar_menu(self: &Rc<Self>, event: &gdk::EventButton) {
        let menu = gtk::Menu::new();

        let item_add_folder = gtk::MenuItem::with_label("Agregar carpeta...");
        {
            let app_weak = Rc::downgrade(self);
            item_add_folder.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    app.prompt_add_folder(true);
                }
            });
        }

        let item_add_app = gtk::MenuItem::with_label("Agregar aplicación...");
        {
            let app_weak = Rc::downgrade(self);
            item_add_app.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade()
                    && let Some(new_item) = show_app_picker_dialog(&app.window)
                {
                    if let Ok(mut cfg) = app.config.try_borrow_mut()
                        && let Some(ref mut sec) = cfg.secondary_bar
                    {
                        sec.apps.push(new_item);
                        save_config(&cfg);
                    }
                    app.render_secondary();
                }
            });
        }

        let next_pos_opt = self.config.try_borrow().ok().and_then(|c| {
            c.secondary_bar
                .as_ref()
                .and_then(|s| next_non_overlapping_position(&c.position, &s.position))
        });
        let toggle_label = match next_pos_opt.as_deref() {
            Some(pos_name) => format!("Alternar posición ({pos_name})"),
            None => "Alternar posición (bloqueado)".to_string(),
        };
        let item_toggle_pos = gtk::MenuItem::with_label(&toggle_label);
        item_toggle_pos.set_sensitive(next_pos_opt.is_some());
        {
            let app_weak = Rc::downgrade(self);
            item_toggle_pos.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    app.toggle_secondary_position();
                }
            });
        }

        let item_hide_bar = gtk::MenuItem::with_label("Ocultar esta barra");
        {
            let app_weak = Rc::downgrade(self);
            item_hide_bar.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    app.set_secondary_hidden(true);
                }
            });
        }

        let item_del_bar = gtk::MenuItem::with_label("Borrar esta barra");
        {
            let app_weak = Rc::downgrade(self);
            item_del_bar.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    app.delete_secondary_bar();
                }
            });
        }

        menu.append(&item_add_folder);
        menu.append(&item_add_app);
        menu.append(&gtk::SeparatorMenuItem::new());
        menu.append(&item_toggle_pos);
        menu.append(&item_hide_bar);
        menu.append(&gtk::SeparatorMenuItem::new());
        menu.append(&item_del_bar);
        menu.show_all();
        menu.popup_at_pointer(Some(event));
    }

    pub fn prompt_add_folder(self: &Rc<Self>, is_secondary: bool) {
        let chooser = gtk::FileChooserNative::new(
            Some("Seleccionar carpeta para el Dock"),
            Some(&self.window),
            gtk::FileChooserAction::SelectFolder,
            Some("Agregar"),
            Some("Cancelar"),
        );
        if chooser.run() == gtk::ResponseType::Accept
            && let Some(path) = chooser.filename()
            && let Some(folder_item) = create_folder_item(&path)
        {
            if let Ok(mut cfg) = self.config.try_borrow_mut() {
                if is_secondary {
                    if let Some(ref mut sec) = cfg.secondary_bar {
                        sec.apps.push(folder_item);
                        save_config(&cfg);
                    }
                } else {
                    cfg.apps.push(folder_item);
                    save_config(&cfg);
                }
            }
            if is_secondary {
                self.render_secondary();
            } else {
                self.render();
            }
        }
    }

    fn load_item_pixbuf(item: &DockItem, size: i32) -> Option<Pixbuf> {
        if !item.custom_icon_path.is_empty()
            && Path::new(&item.custom_icon_path).exists()
            && let Ok(pb) = Pixbuf::from_file_at_scale(&item.custom_icon_path, size, size, true)
        {
            return Some(pb);
        }

        if !item.icon.is_empty()
            && Path::new(&item.icon).is_file()
            && let Ok(pb) = Pixbuf::from_file_at_scale(&item.icon, size, size, true)
        {
            return Some(pb);
        }

        if let Some(theme) = gtk::IconTheme::default() {
            if let Ok(Some(pb)) =
                theme.load_icon(&item.icon, size, gtk::IconLookupFlags::FORCE_SIZE)
            {
                return Some(pb);
            }

            if let Some(stem) = Path::new(&item.icon).file_stem().and_then(|s| s.to_str())
                && stem != item.icon
                && let Ok(Some(pb)) = theme.load_icon(stem, size, gtk::IconLookupFlags::FORCE_SIZE)
            {
                return Some(pb);
            }
        }

        if let Some(found_path) = resolve_icon_file(&item.icon, &item.working_dir)
            && let Ok(pb) = Pixbuf::from_file_at_scale(&found_path, size, size, true)
        {
            return Some(pb);
        }

        if let Some(theme) = gtk::IconTheme::default()
            && let Ok(Some(pb)) = theme.load_icon(
                "application-x-executable",
                size,
                gtk::IconLookupFlags::FORCE_SIZE,
            )
        {
            return Some(pb);
        }

        None
    }

    pub fn render(self: &Rc<Self>) {
        for child in self.main_box.children() {
            self.main_box.remove(&child);
        }
        if let Ok(mut anims) = self.hover_anims.try_borrow_mut() {
            anims.clear();
        }

        let (apps, icon_sz, is_vertical, show_add_btn, auto_hide, hover_zoom, hover_zoom_pct) = {
            let Ok(cfg) = self.config.try_borrow() else {
                return;
            };
            let vert = matches!(cfg.position.as_str(), "left" | "right");
            (
                cfg.apps.clone(),
                cfg.icon_size,
                vert,
                cfg.show_add_button,
                cfg.auto_hide,
                cfg.hover_zoom,
                cfg.hover_zoom_pct,
            )
        };

        let style = ItemRenderStyle {
            icon_sz,
            is_vertical,
            hover_zoom,
            zoom_factor: 1.0 + (hover_zoom_pct.clamp(1.0, 50.0) / 100.0),
            is_secondary: false,
        };

        for (index, item) in apps.iter().enumerate() {
            let widget = self.build_item_widget(index, item, style);
            self.main_box.pack_start(&widget, false, false, 1);
        }

        if show_add_btn {
            let add_btn = gtk::Button::new();
            add_btn.set_tooltip_text(Some("Agregar carpeta o aplicación"));
            let add_img =
                gtk::Image::from_icon_name(Some("list-add-symbolic"), gtk::IconSize::Button);
            add_btn.add(&add_img);

            let app_weak = Rc::downgrade(self);
            add_btn.connect_clicked(move |btn| {
                if let Some(app) = app_weak.upgrade() {
                    let menu = gtk::Menu::new();
                    let m_folder = gtk::MenuItem::with_label("Carpeta...");
                    let m_app = gtk::MenuItem::with_label("Aplicación...");

                    let w1 = Rc::downgrade(&app);
                    m_folder.connect_activate(move |_| {
                        if let Some(a) = w1.upgrade() {
                            a.prompt_add_folder(false);
                        }
                    });

                    let w2 = Rc::downgrade(&app);
                    m_app.connect_activate(move |_| {
                        if let Some(a) = w2.upgrade()
                            && let Some(new_item) = show_app_picker_dialog(&a.window)
                        {
                            if let Ok(mut cfg) = a.config.try_borrow_mut() {
                                cfg.apps.push(new_item);
                                save_config(&cfg);
                            }
                            a.render();
                        }
                    });

                    menu.append(&m_folder);
                    menu.append(&m_app);
                    menu.show_all();
                    menu.popup_at_widget(btn, gdk::Gravity::East, gdk::Gravity::West, None);
                }
            });

            self.main_box.pack_start(&add_btn, false, false, 2);
        }

        self.update_layout();

        let phase = self
            .slide_phase
            .try_borrow()
            .map(|ph| *ph)
            .unwrap_or(SlidePhase::IdleVisible);

        if auto_hide && phase == SlidePhase::IdleHidden {
            self.window.hide();
        } else {
            self.window.show_all();
        }
    }

    pub fn render_secondary(self: &Rc<Self>) {
        self.sync_secondary_window();

        let sec_data = {
            let Ok(cfg) = self.config.try_borrow() else {
                return;
            };
            let Some(ref sec) = cfg.secondary_bar else {
                return;
            };
            (
                sec.apps.clone(),
                cfg.icon_size,
                matches!(sec.position.as_str(), "left" | "right"),
                cfg.show_add_button,
                cfg.auto_hide,
                cfg.hover_zoom,
                1.0 + (cfg.hover_zoom_pct.clamp(1.0, 50.0) / 100.0),
                sec.hidden,
            )
        };

        let (
            apps,
            icon_sz,
            is_vertical,
            show_add_btn,
            auto_hide,
            hover_zoom,
            zoom_factor,
            is_hidden,
        ) = sec_data;

        if let Ok(sec_opt) = self.secondary.try_borrow()
            && let Some(ref sec_win) = *sec_opt
        {
            for child in sec_win.main_box.children() {
                sec_win.main_box.remove(&child);
            }
            if let Ok(mut anims) = sec_win.hover_anims.try_borrow_mut() {
                anims.clear();
            }
        }

        let style = ItemRenderStyle {
            icon_sz,
            is_vertical,
            hover_zoom,
            zoom_factor,
            is_secondary: true,
        };

        for (index, item) in apps.iter().enumerate() {
            let widget = self.build_item_widget(index, item, style);
            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                sec_win.main_box.pack_start(&widget, false, false, 1);
            }
        }

        if show_add_btn {
            let add_btn = gtk::Button::new();
            add_btn.set_tooltip_text(Some("Agregar carpeta o aplicación"));
            let add_img =
                gtk::Image::from_icon_name(Some("list-add-symbolic"), gtk::IconSize::Button);
            add_btn.add(&add_img);

            let app_weak = Rc::downgrade(self);
            add_btn.connect_clicked(move |btn| {
                if let Some(app) = app_weak.upgrade() {
                    let menu = gtk::Menu::new();
                    let m_folder = gtk::MenuItem::with_label("Carpeta...");
                    let m_app = gtk::MenuItem::with_label("Aplicación...");

                    let w1 = Rc::downgrade(&app);
                    m_folder.connect_activate(move |_| {
                        if let Some(a) = w1.upgrade() {
                            a.prompt_add_folder(true);
                        }
                    });

                    let w2 = Rc::downgrade(&app);
                    m_app.connect_activate(move |_| {
                        if let Some(a) = w2.upgrade()
                            && let Some(new_item) = show_app_picker_dialog(&a.window)
                        {
                            if let Ok(mut cfg) = a.config.try_borrow_mut()
                                && let Some(ref mut sec) = cfg.secondary_bar
                            {
                                sec.apps.push(new_item);
                                save_config(&cfg);
                            }
                            a.render_secondary();
                        }
                    });

                    menu.append(&m_folder);
                    menu.append(&m_app);
                    menu.show_all();
                    menu.popup_at_widget(btn, gdk::Gravity::East, gdk::Gravity::West, None);
                }
            });

            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                sec_win.main_box.pack_start(&add_btn, false, false, 2);
            }
        }

        self.update_secondary_layout();

        if is_hidden {
            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                sec_win.window.hide();
            }
            return;
        }

        let phase = self
            .secondary
            .try_borrow()
            .ok()
            .and_then(|s| {
                s.as_ref()
                    .and_then(|w| w.slide_phase.try_borrow().ok().map(|p| *p))
            })
            .unwrap_or(SlidePhase::IdleVisible);

        if let Ok(sec_opt) = self.secondary.try_borrow()
            && let Some(ref sec_win) = *sec_opt
        {
            if auto_hide && phase == SlidePhase::IdleHidden {
                sec_win.window.hide();
            } else {
                sec_win.window.show_all();
            }
        }
    }

    fn build_item_widget(
        self: &Rc<Self>,
        index: usize,
        item: &DockItem,
        style: ItemRenderStyle,
    ) -> gtk::Overlay {
        let overlay = gtk::Overlay::new();
        let btn = gtk::Button::new();
        btn.add_events(gdk::EventMask::ENTER_NOTIFY_MASK | gdk::EventMask::LEAVE_NOTIFY_MASK);
        let btn_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        btn.add(&btn_box);
        overlay.add(&btn);

        let base_pb = Self::load_item_pixbuf(item, style.icon_sz);
        if let Some(ref pb) = base_pb {
            let img = gtk::Image::from_pixbuf(Some(pb));
            btn_box.pack_start(&img, false, false, 0);

            let anim_entry = Rc::new(RefCell::new(HoverIconAnim {
                base_pixbuf: Some(pb.clone()),
                image: img,
                base_size: style.icon_sz,
                zoom_factor: style.zoom_factor,
                current_scale: 1.0,
                start_scale: 1.0,
                target_scale: 1.0,
                start_time: None,
                dir: ZoomDir::Idle,
            }));

            if style.is_secondary {
                if let Ok(sec_opt) = self.secondary.try_borrow()
                    && let Some(ref sec_win) = *sec_opt
                    && let Ok(mut list) = sec_win.hover_anims.try_borrow_mut()
                {
                    list.push(Rc::clone(&anim_entry));
                }
            } else if let Ok(mut list) = self.hover_anims.try_borrow_mut() {
                list.push(Rc::clone(&anim_entry));
            }

            {
                let anim_in = Rc::clone(&anim_entry);
                let app_weak = Rc::downgrade(self);
                let fallback_zoom = style.hover_zoom;
                let fallback_factor = style.zoom_factor;
                btn.connect_enter_notify_event(move |_, _| {
                    let (enabled, factor) = app_weak
                        .upgrade()
                        .and_then(|a| {
                            a.config.try_borrow().ok().map(|c| {
                                (
                                    c.hover_zoom,
                                    1.0 + (c.hover_zoom_pct.clamp(1.0, 50.0) / 100.0),
                                )
                            })
                        })
                        .unwrap_or((fallback_zoom, fallback_factor));
                    if let Ok(mut an) = anim_in.try_borrow_mut() {
                        an.zoom_factor = factor;
                    }
                    Self::trigger_hover_zoom(&anim_in, true, enabled);
                    glib::Propagation::Proceed
                });
            }

            {
                let anim_out = Rc::clone(&anim_entry);
                let app_weak = Rc::downgrade(self);
                let fallback_zoom = style.hover_zoom;
                btn.connect_leave_notify_event(move |_, _| {
                    let enabled = app_weak
                        .upgrade()
                        .and_then(|a| a.config.try_borrow().ok().map(|c| c.hover_zoom))
                        .unwrap_or(fallback_zoom);
                    Self::trigger_hover_zoom(&anim_out, false, enabled);
                    glib::Propagation::Proceed
                });
            }
        } else {
            let short: String = item.name.chars().take(2).collect();
            btn_box.pack_start(&gtk::Label::new(Some(&short)), false, false, 0);
        }

        if item.show_name {
            let lbl = gtk::Label::new(Some(&item.name));
            lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            lbl.set_max_width_chars(8);
            lbl.style_context().add_class("item-label");
            btn_box.pack_start(&lbl, false, false, 0);
        }

        if !item.badge_color.is_empty() && item.badge_color != "none" {
            let badge = gtk::DrawingArea::new();
            badge.set_size_request(10, 10);
            let color = item.badge_color.clone();
            badge.connect_draw(move |_, cr| {
                match color.as_str() {
                    "red" => cr.set_source_rgb(0.9, 0.2, 0.2),
                    "green" => cr.set_source_rgb(0.2, 0.8, 0.2),
                    "blue" => cr.set_source_rgb(0.2, 0.5, 0.9),
                    "yellow" => cr.set_source_rgb(0.9, 0.8, 0.2),
                    _ => cr.set_source_rgb(0.5, 0.5, 0.5),
                }
                cr.arc(5.0, 5.0, 4.0, 0.0, 2.0 * std::f64::consts::PI);
                let _ = cr.fill();
                glib::Propagation::Proceed
            });
            badge.set_halign(gtk::Align::End);
            badge.set_valign(gtk::Align::Start);
            badge.set_margin_top(3);
            badge.set_margin_end(3);
            overlay.add_overlay(&badge);
        }

        if item.item_type == "folder"
            && item.show_count
            && let Some(cnt) = count_visible_entries(&item.path)
        {
            let cnt_lbl = gtk::Label::new(Some(&cnt.to_string()));
            cnt_lbl.style_context().add_class("count-pill");
            cnt_lbl.set_halign(gtk::Align::End);
            cnt_lbl.set_valign(gtk::Align::End);
            overlay.add_overlay(&cnt_lbl);
        }

        btn.set_tooltip_text(Some(&item.name));

        {
            let item_clone = item.clone();
            let app_weak = Rc::downgrade(self);
            btn.connect_clicked(move |_| {
                if let Err(err) = launch_item(&item_clone)
                    && let Some(app) = app_weak.upgrade()
                {
                    show_error(&app.window, &err);
                }
            });
        }

        {
            let app_weak = Rc::downgrade(self);
            let is_sec = style.is_secondary;
            btn.connect_button_press_event(move |_, event| {
                if event.button() == 3 {
                    if let Some(app) = app_weak.upgrade() {
                        app.popup_item_menu(event, index, is_sec);
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        let internal_target = vec![gtk::TargetEntry::new(
            DOCK_ITEM_MIME,
            gtk::TargetFlags::SAME_APP,
            0,
        )];

        btn.drag_source_set(
            gdk::ModifierType::BUTTON1_MASK,
            &internal_target,
            gdk::DragAction::MOVE,
        );
        if let Some(pb) = Self::load_item_pixbuf(item, (style.icon_sz as f32 * 0.85) as i32) {
            btn.drag_source_set_icon_pixbuf(&pb);
        }

        btn.connect_drag_data_get(move |_, _, selection, _, _| {
            let atom = gdk::Atom::intern(DOCK_ITEM_MIME);
            selection.set(&atom, 8, index.to_string().as_bytes());
        });

        btn.drag_dest_set(
            gtk::DestDefaults::DROP | gtk::DestDefaults::HIGHLIGHT,
            &internal_target,
            gdk::DragAction::MOVE,
        );

        let before_class = if style.is_vertical {
            "drop-before-v"
        } else {
            "drop-before-h"
        };
        let after_class = if style.is_vertical {
            "drop-after-v"
        } else {
            "drop-after-h"
        };

        let is_vert = style.is_vertical;
        btn.connect_drag_motion(move |widget, ctx, x, y, time| {
            let alloc = widget.allocation();
            let is_before = if is_vert {
                y < alloc.height() / 2
            } else {
                x < alloc.width() / 2
            };
            let sc = widget.style_context();
            sc.remove_class(before_class);
            sc.remove_class(after_class);
            if is_before {
                sc.add_class(before_class);
            } else {
                sc.add_class(after_class);
            }
            ctx.drag_status(gdk::DragAction::MOVE, time);
            true
        });

        btn.connect_drag_leave(move |widget, _, _| {
            let sc = widget.style_context();
            sc.remove_class(before_class);
            sc.remove_class(after_class);
        });

        {
            let app_weak = Rc::downgrade(self);
            let is_sec = style.is_secondary;
            btn.connect_drag_data_received(move |widget, ctx, x, y, selection, _, time| {
                let sc = widget.style_context();
                sc.remove_class(before_class);
                sc.remove_class(after_class);

                let raw = selection.data();
                if let Ok(from_str) = std::str::from_utf8(&raw)
                    && let Ok(from_idx) = from_str.trim().parse::<usize>()
                {
                    let alloc = widget.allocation();
                    let insert_after = if is_vert {
                        y >= alloc.height() / 2
                    } else {
                        x >= alloc.width() / 2
                    };

                    if let Some(app) = app_weak.upgrade() {
                        app.reorder_item(from_idx, index, insert_after, is_sec);
                    }
                }
                ctx.drag_finish(true, false, time);
            });
        }

        overlay
    }

    fn reorder_item(
        self: &Rc<Self>,
        from_idx: usize,
        target_idx: usize,
        insert_after: bool,
        is_secondary: bool,
    ) {
        let mut changed = false;
        if let Ok(mut cfg) = self.config.try_borrow_mut() {
            let apps = if is_secondary {
                match cfg.secondary_bar.as_mut() {
                    Some(sec) => &mut sec.apps,
                    None => return,
                }
            } else {
                &mut cfg.apps
            };
            let len = apps.len();
            if from_idx < len && target_idx < len && from_idx != target_idx {
                let item = apps.remove(from_idx);
                let mut dest = if from_idx < target_idx {
                    target_idx - 1
                } else {
                    target_idx
                };
                if insert_after {
                    dest += 1;
                }
                dest = dest.min(apps.len());
                apps.insert(dest, item);
                save_config(&cfg);
                changed = true;
            }
        }
        if changed {
            if is_secondary {
                self.render_secondary();
            } else {
                self.render();
            }
        }
    }

    fn popup_item_menu(
        self: &Rc<Self>,
        event: &gdk::EventButton,
        index: usize,
        is_secondary: bool,
    ) {
        let item_data = {
            let Ok(cfg) = self.config.try_borrow() else {
                return;
            };
            let list = if is_secondary {
                cfg.secondary_bar.as_ref().map(|s| s.apps.as_slice())
            } else {
                Some(cfg.apps.as_slice())
            };
            match list.and_then(|l| l.get(index)) {
                Some(it) => it.clone(),
                None => return,
            }
        };

        let menu = gtk::Menu::new();

        let item_rename = gtk::MenuItem::with_label("Renombrar");
        {
            let app_weak = Rc::downgrade(self);
            let current_name = item_data.name.clone();
            item_rename.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade()
                    && let Some(new_name) = show_rename_dialog(&app.window, &current_name)
                    && let Ok(mut cfg) = app.config.try_borrow_mut()
                {
                    let target_opt = if is_secondary {
                        cfg.secondary_bar
                            .as_mut()
                            .and_then(|s| s.apps.get_mut(index))
                    } else {
                        cfg.apps.get_mut(index)
                    };
                    if let Some(it) = target_opt {
                        it.name = new_name;
                        save_config(&cfg);
                        drop(cfg);
                        if is_secondary {
                            app.render_secondary();
                        } else {
                            app.render();
                        }
                    }
                }
            });
        }
        menu.append(&item_rename);

        if item_data.item_type == "folder" {
            let item_customize = gtk::MenuItem::with_label("Personalizar Carpeta...");
            {
                let app_weak = Rc::downgrade(self);
                item_customize.connect_activate(move |_| {
                    if let Some(app) = app_weak.upgrade() {
                        let mut draft_item = {
                            let Ok(cfg) = app.config.try_borrow() else {
                                return;
                            };
                            let list = if is_secondary {
                                cfg.secondary_bar.as_ref().map(|s| s.apps.as_slice())
                            } else {
                                Some(cfg.apps.as_slice())
                            };
                            match list.and_then(|l| l.get(index)) {
                                Some(it) => it.clone(),
                                None => return,
                            }
                        };

                        if show_folder_customizer(&app.window, &mut draft_item)
                            && let Ok(mut cfg) = app.config.try_borrow_mut()
                        {
                            let target_opt = if is_secondary {
                                cfg.secondary_bar
                                    .as_mut()
                                    .and_then(|s| s.apps.get_mut(index))
                            } else {
                                cfg.apps.get_mut(index)
                            };
                            if let Some(it) = target_opt {
                                *it = draft_item;
                                save_config(&cfg);
                                drop(cfg);
                                if is_secondary {
                                    app.render_secondary();
                                } else {
                                    app.render();
                                }
                            }
                        }
                    }
                });
            }
            menu.append(&item_customize);

            if let Some(sub) = Self::build_folder_submenu(&item_data.path) {
                let item_quick = gtk::MenuItem::with_label("Contenido Rápido");
                item_quick.set_submenu(Some(&sub));
                menu.append(&item_quick);
            }
        }

        menu.append(&gtk::SeparatorMenuItem::new());

        let item_delete = gtk::MenuItem::with_label("Quitar del Dock");
        {
            let app_weak = Rc::downgrade(self);
            item_delete.connect_activate(move |_| {
                if let Some(app) = app_weak.upgrade() {
                    if let Ok(mut cfg) = app.config.try_borrow_mut() {
                        let removed = if is_secondary {
                            if let Some(ref mut sec) = cfg.secondary_bar
                                && index < sec.apps.len()
                            {
                                sec.apps.remove(index);
                                true
                            } else {
                                false
                            }
                        } else if index < cfg.apps.len() {
                            cfg.apps.remove(index);
                            true
                        } else {
                            false
                        };
                        if removed {
                            save_config(&cfg);
                        }
                    }
                    if is_secondary {
                        app.render_secondary();
                    } else {
                        app.render();
                    }
                }
            });
        }
        menu.append(&item_delete);

        menu.show_all();
        menu.popup_at_pointer(Some(event));
    }

    fn build_folder_submenu(folder_path: &str) -> Option<gtk::Menu> {
        let entries = fs::read_dir(folder_path).ok()?;
        let mut names: Vec<(String, String)> = entries
            .flatten()
            .filter_map(|e| {
                let fname = e.file_name().to_str()?.to_string();
                if fname.starts_with('.') {
                    return None;
                }
                let full = e.path().to_string_lossy().to_string();
                Some((fname, full))
            })
            .collect();

        names.sort_by_key(|a| a.0.to_lowercase());
        if names.is_empty() {
            return None;
        }

        let submenu = gtk::Menu::new();
        for (name, full_path) in names.into_iter().take(12) {
            let label = if name.chars().count() > 26 {
                let short: String = name.chars().take(23).collect();
                format!("{short}...")
            } else {
                name
            };
            let sub_item = gtk::MenuItem::with_label(&label);
            sub_item.connect_activate(move |_| {
                open_path_with_default(&full_path);
            });
            submenu.append(&sub_item);
        }
        Some(submenu)
    }

    pub fn update_layout(&self) {
        let (pos, thickness, icon_sz, keep_above, apps_len, show_add_btn) = {
            let Ok(cfg) = self.config.try_borrow() else {
                return;
            };
            (
                cfg.position.clone(),
                cfg.bar_thickness,
                cfg.icon_size,
                cfg.keep_above,
                cfg.apps.len(),
                cfg.show_add_button,
            )
        };

        self.window.set_keep_above(keep_above);

        let extra_slot = if show_add_btn { 1 } else { 0 };
        let count = (apps_len + extra_slot).max(1) as i32;
        let dynamic_length = (count * (icon_sz + 16)) + 24;

        let display = match gdk::Display::default() {
            Some(d) => d,
            None => return,
        };
        let monitor = display.primary_monitor().or_else(|| display.monitor(0));
        let geom = match monitor {
            Some(m) => m.geometry(),
            None => return,
        };

        let progress = self.slide_progress.try_borrow().map(|v| *v).unwrap_or(1.0);
        let explicit_size = Self::uses_floating_utility_hints(self.is_kde, self.is_windows);
        if !explicit_size {
            self.window.resize(1, 1);
        }

        match pos.as_str() {
            "left" | "right" => {
                self.main_box.set_orientation(gtk::Orientation::Vertical);
                let height = dynamic_length.min(geom.height() - 40);
                self.window.set_size_request(thickness, height);
                if explicit_size {
                    self.window.resize(thickness, height);
                }
                let (_, (x, y)) = Self::compute_positions(&pos, thickness, height, geom, progress);
                self.window.move_(x, y);
            }
            _ => {
                self.main_box.set_orientation(gtk::Orientation::Horizontal);
                let width = dynamic_length.min(geom.width() - 40);
                self.window.set_size_request(width, thickness);
                if explicit_size {
                    self.window.resize(width, thickness);
                }
                let (_, (x, y)) = Self::compute_positions(&pos, thickness, width, geom, progress);
                self.window.move_(x, y);
            }
        }
    }

    pub fn update_secondary_layout(&self) {
        if self.is_secondary_hidden() {
            if let Ok(sec_opt) = self.secondary.try_borrow()
                && let Some(ref sec_win) = *sec_opt
            {
                sec_win.window.hide();
            }
            return;
        }

        let (pos, thickness, icon_sz, keep_above, apps_len, show_add_btn) = {
            let Ok(cfg) = self.config.try_borrow() else {
                return;
            };
            let Some(ref sec) = cfg.secondary_bar else {
                return;
            };
            (
                sec.position.clone(),
                cfg.bar_thickness,
                cfg.icon_size,
                cfg.keep_above,
                sec.apps.len(),
                cfg.show_add_button,
            )
        };

        let progress = self
            .secondary
            .try_borrow()
            .ok()
            .and_then(|s| {
                s.as_ref()
                    .and_then(|w| w.slide_progress.try_borrow().ok().map(|v| *v))
            })
            .unwrap_or(1.0);

        let display = match gdk::Display::default() {
            Some(d) => d,
            None => return,
        };
        let monitor = display.primary_monitor().or_else(|| display.monitor(0));
        let geom = match monitor {
            Some(m) => m.geometry(),
            None => return,
        };

        let extra_slot = if show_add_btn { 1 } else { 0 };
        let count = (apps_len + extra_slot).max(1) as i32;
        let dynamic_length = (count * (icon_sz + 16)) + 24;

        let explicit_size = Self::uses_floating_utility_hints(self.is_kde, self.is_windows);

        if let Ok(sec_opt) = self.secondary.try_borrow()
            && let Some(ref sec_win) = *sec_opt
        {
            sec_win.window.set_keep_above(keep_above);
            if !explicit_size {
                sec_win.window.resize(1, 1);
            }

            match pos.as_str() {
                "left" | "right" => {
                    sec_win.main_box.set_orientation(gtk::Orientation::Vertical);
                    let height = dynamic_length.min(geom.height() - 40);
                    sec_win.window.set_size_request(thickness, height);
                    if explicit_size {
                        sec_win.window.resize(thickness, height);
                    }
                    let (_, (x, y)) =
                        Self::compute_positions(&pos, thickness, height, geom, progress);
                    sec_win.window.move_(x, y);
                }
                _ => {
                    sec_win
                        .main_box
                        .set_orientation(gtk::Orientation::Horizontal);
                    let width = dynamic_length.min(geom.width() - 40);
                    sec_win.window.set_size_request(width, thickness);
                    if explicit_size {
                        sec_win.window.resize(width, thickness);
                    }
                    let (_, (x, y)) =
                        Self::compute_positions(&pos, thickness, width, geom, progress);
                    sec_win.window.move_(x, y);
                }
            }
        }
    }
}
