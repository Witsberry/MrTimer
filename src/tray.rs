//! System tray / menu bar icon.
//! Linux: StatusNotifierItem over D-Bus (ksni, no GTK).
//! Windows and macOS: tray-icon. macOS also shows the elapsed time as text
//! in the menu bar.
//!
//! Menu clicks become `TrayCmd`s on a channel; the app applies them in
//! `App::logic`, which eframe runs even while the window is hidden.

use crate::model::Id;
use eframe::egui;
use std::sync::mpsc::Sender;

#[derive(Clone, Debug, PartialEq)]
pub enum TrayCmd {
    Show,
    Toggle,
    Break,
    Start(Option<Id>),
    /// Show or hide the floating mini timer.
    Mini,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Idle,
    Work,
    Break,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct TrayState {
    pub mode: Mode,
    /// Project / activity name.
    pub label: String,
    /// `1:06`, empty when idle.
    pub elapsed: String,
    /// Recent projects for quick start.
    pub projects: Vec<(Id, String)>,
}

impl TrayState {
    fn summary(&self) -> String {
        match self.mode {
            Mode::Idle => "Not tracking".into(),
            Mode::Work => format!("{} · {}", self.label, self.elapsed),
            Mode::Break => format!("Break · {}", self.elapsed),
        }
    }
}

/// 32x32 RGBA, pre-rendered from assets/brand/tray-*.svg by tools/brand.py:
/// the stopwatch with a coral (work) or amber (break) arc.
fn icon_rgba(mode: Mode) -> Vec<u8> {
    match mode {
        Mode::Idle => include_bytes!("../assets/icons/tray-idle-32.rgba").to_vec(),
        Mode::Work => include_bytes!("../assets/icons/tray-work-32.rgba").to_vec(),
        Mode::Break => include_bytes!("../assets/icons/tray-break-32.rgba").to_vec(),
    }
}

fn send(tx: &Sender<TrayCmd>, ctx: &egui::Context, cmd: TrayCmd) {
    let _ = tx.send(cmd);
    ctx.request_repaint();
}

// ---------------------------------------------------------------- Linux

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::blocking::{Handle, TrayMethods};
    use ksni::menu::{MenuItem, StandardItem, SubMenu};

    struct KTray {
        tx: Sender<TrayCmd>,
        ctx: egui::Context,
        st: TrayState,
    }

    fn item(label: &str, cmd: TrayCmd) -> MenuItem<KTray> {
        StandardItem {
            label: label.into(),
            activate: Box::new(move |t: &mut KTray| send(&t.tx, &t.ctx, cmd.clone())),
            ..Default::default()
        }
        .into()
    }

    impl ksni::Tray for KTray {
        fn id(&self) -> String {
            "Mr.Timer".into()
        }
        fn title(&self) -> String {
            format!("Mr.Timer: {}", self.st.summary())
        }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            // ksni wants ARGB in network byte order.
            let rgba = icon_rgba(self.st.mode);
            let data = rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            vec![ksni::Icon { width: 32, height: 32, data }]
        }
        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip { title: "Mr.Timer".into(), description: self.st.summary(), ..Default::default() }
        }
        fn activate(&mut self, _x: i32, _y: i32) {
            send(&self.tx, &self.ctx, TrayCmd::Show);
        }
        fn menu(&self) -> Vec<MenuItem<Self>> {
            let mut m = vec![
                StandardItem { label: self.st.summary(), enabled: false, ..Default::default() }.into(),
                MenuItem::Separator,
            ];
            match self.st.mode {
                Mode::Work => {
                    m.push(item("Stop", TrayCmd::Toggle));
                    m.push(item("Take a break", TrayCmd::Break));
                }
                Mode::Break => m.push(item("Resume work", TrayCmd::Toggle)),
                Mode::Idle => m.push(item("Start", TrayCmd::Toggle)),
            }
            if !self.st.projects.is_empty() {
                m.push(
                    SubMenu {
                        label: "Start project".into(),
                        submenu: self.st.projects.iter().map(|(id, n)| item(n, TrayCmd::Start(Some(id.clone())))).collect(),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            m.push(MenuItem::Separator);
            m.push(item("Open Mr.Timer", TrayCmd::Show));
            m.push(item("Floating timer", TrayCmd::Mini));
            m.push(item("Quit", TrayCmd::Quit));
            m
        }
    }

    pub struct Tray {
        handle: Handle<KTray>,
    }

    impl Tray {
        pub fn new(tx: Sender<TrayCmd>, ctx: egui::Context) -> Option<Self> {
            let t = KTray { tx, ctx, st: TrayState::default() };
            match t.spawn() {
                Ok(handle) => Some(Self { handle }),
                Err(e) => {
                    eprintln!("mrtimer: no system tray available ({e})");
                    None
                }
            }
        }
        pub fn update(&mut self, st: &TrayState) {
            let st = st.clone();
            self.handle.update(move |t| t.st = st);
        }
    }
}

// ---------------------------------------------------------- Windows / macOS

#[cfg(any(windows, target_os = "macos"))]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

    type Actions = Arc<Mutex<HashMap<String, TrayCmd>>>;

    pub struct Tray {
        icon: TrayIcon,
        actions: Actions,
        mode: Option<Mode>,
    }

    fn icon(mode: Mode) -> Option<Icon> {
        Icon::from_rgba(icon_rgba(mode), 32, 32).ok()
    }

    impl Tray {
        pub fn new(tx: Sender<TrayCmd>, ctx: egui::Context) -> Option<Self> {
            let actions: Actions = Default::default();
            {
                let (a, tx, ctx) = (actions.clone(), tx.clone(), ctx.clone());
                MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
                    if let Some(cmd) = a.lock().ok().and_then(|m| m.get(&e.id.0).cloned()) {
                        send(&tx, &ctx, cmd);
                    }
                })));
            }
            #[cfg(windows)]
            TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } = e
                {
                    send(&tx, &ctx, TrayCmd::Show);
                }
            }));
            #[cfg(not(windows))]
            {
                let _ = (&tx, &ctx);
                TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
            }
            let icon = TrayIconBuilder::new()
                .with_icon(icon(Mode::Idle)?)
                .with_tooltip("Mr.Timer")
                .with_menu_on_left_click(cfg!(target_os = "macos"))
                .build()
                .map_err(|e| eprintln!("mrtimer: tray unavailable ({e})"))
                .ok()?;
            let mut t = Self { icon, actions, mode: None };
            t.update(&TrayState::default());
            Some(t)
        }

        pub fn update(&mut self, st: &TrayState) {
            let menu = Menu::new();
            let mut map = HashMap::new();
            let mut add = |m: &dyn Fn(&MenuItem) -> (), label: &str, cmd: TrayCmd| {
                let it = MenuItem::new(label, true, None);
                map.insert(it.id().0.clone(), cmd);
                m(&it);
            };
            let _ = menu.append(&MenuItem::new(st.summary(), false, None));
            let _ = menu.append(&PredefinedMenuItem::separator());
            let to_menu = |it: &MenuItem| {
                let _ = menu.append(it);
            };
            match st.mode {
                Mode::Work => {
                    add(&to_menu, "Stop", TrayCmd::Toggle);
                    add(&to_menu, "Take a break", TrayCmd::Break);
                }
                Mode::Break => add(&to_menu, "Resume work", TrayCmd::Toggle),
                Mode::Idle => add(&to_menu, "Start", TrayCmd::Toggle),
            }
            if !st.projects.is_empty() {
                let sub = Submenu::new("Start project", true);
                let to_sub = |it: &MenuItem| {
                    let _ = sub.append(it);
                };
                for (id, n) in &st.projects {
                    add(&to_sub, n, TrayCmd::Start(Some(id.clone())));
                }
                let _ = menu.append(&sub);
            }
            let _ = menu.append(&PredefinedMenuItem::separator());
            add(&to_menu, "Open Mr.Timer", TrayCmd::Show);
            add(&to_menu, "Floating timer", TrayCmd::Mini);
            add(&to_menu, "Quit", TrayCmd::Quit);
            if let Ok(mut a) = self.actions.lock() {
                *a = map;
            }
            self.icon.set_menu(Some(Box::new(menu)));
            let _ = self.icon.set_tooltip(Some(format!("Mr.Timer: {}", st.summary())));
            if self.mode != Some(st.mode) {
                let _ = self.icon.set_icon(icon(st.mode));
                self.mode = Some(st.mode);
            }
            #[cfg(target_os = "macos")]
            self.icon.set_title(if st.elapsed.is_empty() { None } else { Some(st.elapsed.as_str()) });
        }
    }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
mod imp {
    use super::*;
    pub struct Tray;
    impl Tray {
        pub fn new(_: Sender<TrayCmd>, _: egui::Context) -> Option<Self> {
            None
        }
        pub fn update(&mut self, _: &TrayState) {}
    }
}

pub use imp::Tray;
