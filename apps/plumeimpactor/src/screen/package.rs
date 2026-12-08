//! The install screen (boards 7, 8, 9): the app's own view first, then More options with every option in groups; the
//! label between them swaps the two with round 6's motion (`motion.rs`).
use std::path::PathBuf;
use std::time::Instant;

use iced::Alignment::{Center, End};
use iced::Length::Fill;
use iced::widget::text::LineHeight;
use iced::widget::{
    Column, button, column, container, hover, image, row, rule, scrollable, stack, text, text_input,
};
use iced::{Border, Color, Element, Padding, Radians, Rotation, Shadow, Task, Vector};
use plume_utils::{Package, PlistInfoTrait, SignerInstallMode, SignerMode, SignerOptions};
use rust_i18n::t;
use tiny_skia::{FillRule, Mask, Path, PathBuilder, Transform};

use crate::appearance::{
    self, Align, GAP, GUTTER, INTER_MEDIUM, INTER_SEMIBOLD, LINE, Look, RADIUS, Symbol, nudge,
    popover, ringed, shift, standby, style, switch, symbol, symbol_stroke, tick,
};
use crate::motion::{self, Direction, Parts};

/// More options' list, snapped back to its top each time it opens.
pub const OPTIONS: &str = "install-options";
const MENU_W: f32 = 250.0;

#[derive(Debug, Clone)]
pub enum Message {
    UpdateCustomName(String),
    UpdateCustomIdentifier(String),
    UpdateCustomVersion(String),
    ToggleMinimumOsVersion(bool),
    ToggleFileSharing(bool),
    ToggleIpadFullscreen(bool),
    ToggleGameMode(bool),
    ToggleProMotion(bool),
    ToggleSingleProfile(bool),
    ToggleLiquidGlass(bool),
    ToggleRefresh(bool),
    ToggleElleKit(bool),
    UpdateSignerMode(SignerMode),
    UpdateInstallMode(SignerInstallMode),
    AddTweak,
    AddBundle,
    SelectedPaths(SelectionKind, Vec<PathBuf>),
    RemoveTweak(usize),
    SetCustomIcon,
    ClearCustomIcon,
    SetCustomEntitlements,
    ClearCustomEntitlements,
    MoreOptions,
    Frame(Instant),
    Menu(Option<Choice>),
    /// The Apple ID row's button: Settings' accounts, or the sign-in window when there's none.
    ChangeAccount,
    Back,
    RequestInstallation,
}

/// The two choices drawn as a field with a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Mode,
    Signing,
}

/// The views swapping: `t` seconds in, as of the last frame; `from`, the scroll handle's strength when a close began.
#[derive(Debug, Clone, Copy)]
struct Moving {
    direction: Direction,
    start: Instant,
    t: f32,
    from: f32,
}

#[derive(Debug, Clone, Copy)]
pub enum SelectionKind {
    Tweak,
    Bundle,
    Image,
    Entitlements,
}

#[derive(Debug, Clone)]
pub struct PackageScreen {
    pub selected_package: Option<Package>,
    pub options: SignerOptions,
    package_icon_handle: Option<image::Handle>,
    custom_icon_path: Option<PathBuf>,
    custom_icon_handle: Option<image::Handle>,
    /// More options is open (or opening).
    advanced: bool,
    transition: Option<Moving>,
    menu: Option<Choice>,
}

impl PackageScreen {
    pub fn new(package: Option<Package>, options: SignerOptions) -> Self {
        let package_icon_handle = package
            .as_ref()
            .and_then(|p| p.app_icon_data.as_ref())
            .and_then(|data| icon_handle_from_bytes(data));

        let custom_icon_path = options.custom_icon.clone();
        let custom_icon_handle = custom_icon_path.as_ref().and_then(icon_handle_from_path);

        Self {
            selected_package: package,
            options,
            package_icon_handle,
            custom_icon_path,
            custom_icon_handle,
            advanced: false,
            transition: None,
            menu: None,
        }
    }

    /// Each part's opacity and offset now.
    fn parts(&self) -> Parts {
        match self.transition {
            Some(m) => motion::parts(m.direction, m.t),
            None => motion::rest(self.advanced),
        }
    }

    /// Frames are needed while the views swap.
    pub fn moving(&self) -> bool {
        self.transition.is_some()
    }

    fn swap(&mut self) -> Task<Message> {
        let now = Instant::now();
        if let Some(m) = self.transition
            && now.duration_since(m.start).as_secs_f32() < m.direction.len()
        {
            return Task::none();
        }
        // Closing while the handle still shows after opening: it fades from there, not from nothing.
        let from = if self.advanced {
            self.transition.map_or(0.0, |_| self.parts().hint)
        } else {
            1.0
        };
        self.advanced = !self.advanced;
        self.menu = None;
        let direction = if self.advanced {
            Direction::Open
        } else {
            Direction::Close
        };
        self.transition = Some(Moving {
            direction,
            start: now,
            t: 0.0,
            from,
        });
        if self.advanced {
            iced::widget::operation::snap_to(
                OPTIONS,
                iced::widget::operation::RelativeOffset::START,
            )
        } else {
            Task::none()
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::UpdateCustomName(name) => {
                let pkg_name = self
                    .selected_package
                    .as_ref()
                    .and_then(|p| p.get_name())
                    .unwrap_or_default();

                if name != pkg_name {
                    self.options.custom_name = Some(name);
                } else {
                    self.options.custom_name = None;
                }
                Task::none()
            }
            Message::UpdateCustomIdentifier(id) => {
                let pkg_id = self
                    .selected_package
                    .as_ref()
                    .and_then(|p| p.get_bundle_identifier())
                    .unwrap_or_default();

                if id != pkg_id {
                    self.options.custom_identifier = Some(id);
                } else {
                    self.options.custom_identifier = None;
                }
                Task::none()
            }
            Message::UpdateCustomVersion(ver) => {
                let pkg_ver = self
                    .selected_package
                    .as_ref()
                    .and_then(|p| p.get_version())
                    .unwrap_or_default();

                if ver != pkg_ver {
                    self.options.custom_version = Some(ver);
                } else {
                    self.options.custom_version = None;
                }
                Task::none()
            }
            Message::ToggleMinimumOsVersion(value) => {
                self.options.features.support_minimum_os_version = value;
                Task::none()
            }
            Message::ToggleFileSharing(value) => {
                self.options.features.support_file_sharing = value;
                Task::none()
            }
            Message::ToggleIpadFullscreen(value) => {
                self.options.features.support_ipad_fullscreen = value;
                Task::none()
            }
            Message::ToggleGameMode(value) => {
                self.options.features.support_game_mode = value;
                Task::none()
            }
            Message::ToggleProMotion(value) => {
                self.options.features.support_pro_motion = value;
                Task::none()
            }
            Message::ToggleSingleProfile(value) => {
                self.options.embedding.single_profile = value;
                Task::none()
            }
            Message::ToggleLiquidGlass(value) => {
                self.options.features.support_liquid_glass = value;
                Task::none()
            }
            Message::ToggleRefresh(value) => {
                self.options.refresh = value;
                Task::none()
            }
            Message::ToggleElleKit(value) => {
                self.options.features.support_ellekit = value;
                Task::none()
            }
            Message::UpdateSignerMode(mode) => {
                self.options.mode = mode;
                self.menu = None;
                Task::none()
            }
            Message::UpdateInstallMode(mode) => {
                self.options.install_mode = mode;
                self.menu = None;
                Task::none()
            }
            Message::MoreOptions => self.swap(),
            Message::Frame(now) => {
                if let Some(m) = &mut self.transition {
                    m.t = super::preview::frame(now.duration_since(m.start).as_secs_f32());
                    if m.t >= m.direction.lasts() {
                        self.transition = None;
                    }
                }
                Task::none()
            }
            Message::Menu(choice) => {
                self.menu = choice;
                Task::none()
            }
            Message::AddTweak => Task::perform(
                async {
                    rfd::FileDialog::new()
                        .add_filter("Tweak files", &["deb", "dylib"])
                        .set_title("Select Tweak File(s)")
                        .pick_files()
                },
                |paths| Message::SelectedPaths(SelectionKind::Tweak, paths.unwrap_or_default()),
            ),
            Message::AddBundle => Task::perform(
                async {
                    rfd::FileDialog::new()
                        .set_title("Select Bundle Folder(s)")
                        .pick_folders()
                        .unwrap_or_default()
                },
                |paths| Message::SelectedPaths(SelectionKind::Bundle, paths),
            ),
            Message::SelectedPaths(kind, paths) => {
                match kind {
                    SelectionKind::Tweak => match &mut self.options.tweaks {
                        Some(tweaks) => tweaks.extend(paths),
                        None => self.options.tweaks = Some(paths),
                    },

                    SelectionKind::Bundle => {
                        for path in paths {
                            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                                if ["framework", "bundle", "appex"].contains(&ext) {
                                    match &mut self.options.tweaks {
                                        Some(tweaks) => tweaks.push(path),
                                        None => self.options.tweaks = Some(vec![path]),
                                    }
                                }
                            }
                        }
                    }
                    SelectionKind::Image => {
                        let path = paths.into_iter().next();
                        if let Some(path) = path {
                            self.options.custom_icon = Some(path.clone());
                            self.custom_icon_path = Some(path.clone());
                            self.custom_icon_handle = icon_handle_from_path(&path);
                        }
                    }
                    SelectionKind::Entitlements => {
                        let path = paths.into_iter().next();
                        if let Some(path) = path {
                            self.options.custom_entitlements = Some(path);
                        }
                    }
                }

                Task::none()
            }
            Message::RemoveTweak(index) => {
                if let Some(tweaks) = &mut self.options.tweaks {
                    if index < tweaks.len() {
                        tweaks.remove(index);
                    }
                }
                Task::none()
            }
            Message::SetCustomIcon => Task::perform(
                async {
                    rfd::FileDialog::new()
                        .add_filter("Image files", &["png", "jpg", "jpeg"])
                        .set_title("Select App Icon")
                        .pick_file()
                },
                |path| Message::SelectedPaths(SelectionKind::Image, path.into_iter().collect()),
            ),
            Message::ClearCustomIcon => {
                self.options.custom_icon = None;
                self.custom_icon_path = None;
                self.custom_icon_handle = None;
                Task::none()
            }
            Message::SetCustomEntitlements => Task::perform(
                async {
                    rfd::FileDialog::new()
                        .add_filter("Entitlements plist", &["plist", "xml", "entitlements"])
                        .set_title("Select Entitlements File")
                        .pick_file()
                },
                |path| {
                    Message::SelectedPaths(SelectionKind::Entitlements, path.into_iter().collect())
                },
            ),
            Message::ClearCustomEntitlements => {
                self.options.custom_entitlements = None;
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// `account`: the Apple ID it signs with, if one is signed in.
    pub fn view(
        &self,
        look: Look,
        has_device: bool,
        account: Option<&str>,
    ) -> Element<'_, Message> {
        let Some(pkg) = &self.selected_package else {
            return column![
                text(t!("options_no_package"))
                    .size(appearance::TEXT_TITLE)
                    .color(look.text),
                text(t!("options_go_back_and_get_package")).color(look.dim),
            ]
            .spacing(appearance::INNER)
            .into();
        };
        let parts = self.parts();
        // Both views stay laid out, the hidden one faded to nothing, so neither has to be made in the middle of the motion.
        let basic = standby(
            !self.advanced,
            shift(
                parts.basic.1,
                inset(self.basic(look, parts.basic.0, pkg, account)),
            ),
        );
        let options = standby(self.advanced, self.options(look, parts));
        column![
            stack![basic, options].width(Fill).height(Fill),
            inset(more_label(look, parts)),
            inset(self.buttons(look, has_device)),
        ]
        .spacing(GAP)
        .into()
    }

    /// The app's name and icon as they'll be installed, for the progress screen.
    pub fn face(&self) -> (String, Option<image::Handle>) {
        let name = self
            .options
            .custom_name
            .clone()
            .or_else(|| self.selected_package.as_ref().and_then(|p| p.get_name()))
            .unwrap_or_default();
        let icon = self.custom_icon_handle.clone().or(self.package_icon_handle.clone());
        (name, icon)
    }

    /// The app's icon; clicked, it asks for another picture (or goes back to the app's own).
    fn icon(
        &self,
        look: Look,
        alpha: f32,
        size: f32,
        badge: f32,
        hang: Vector,
    ) -> Element<'static, Message> {
        let picture: Element<'static, Message> = match self
            .custom_icon_handle
            .as_ref()
            .or(self.package_icon_handle.as_ref())
        {
            Some(handle) => image(handle.clone())
                .width(size)
                .height(size)
                .opacity(alpha)
                .into(),
            None => container(symbol(Symbol::Grid, size * 0.4, look.dim))
                .center(size)
                .style(move |_| container::Style {
                    background: Some(look.raised.into()),
                    border: Border {
                        color: look.line,
                        width: 1.0,
                        radius: (size * IOS_ICON_CORNER_RADIUS_FACTOR).into(),
                    },
                    ..container::Style::default()
                })
                .into(),
        };
        let pencil = container(symbol_stroke(Symbol::Pencil, 10.0, 2.2, look.text))
            .center(badge)
            .style(move |_| container::Style {
                background: Some(look.raised.into()),
                border: Border {
                    color: look.line,
                    width: 1.0,
                    radius: (badge / 2.0).into(),
                },
                ..container::Style::default()
            });
        let corner = container(nudge(hang, pencil))
            .align_right(size)
            .align_bottom(size);
        let message = if self.custom_icon_path.is_some() {
            Message::ClearCustomIcon
        } else {
            Message::SetCustomIcon
        };
        button(stack![picture, corner])
            .padding(0)
            .style(move |_, status| style::bare(look, status))
            .on_press(message)
            .into()
    }

    /// Board 7: the icon, the name, Auto Refresh and the Apple ID, in the middle of the page.
    fn basic(
        &self,
        look: Look,
        alpha: f32,
        pkg: &Package,
        account: Option<&str>,
    ) -> Element<'_, Message> {
        let look = look.fade(alpha);
        let name = self
            .options
            .custom_name
            .clone()
            .or_else(|| pkg.get_name())
            .unwrap_or_default();
        let id = self
            .options
            .custom_identifier
            .clone()
            .or_else(|| pkg.get_bundle_identifier())
            .unwrap_or_default();
        let version = self
            .options
            .custom_version
            .clone()
            .or_else(|| pkg.get_version())
            .unwrap_or_default();
        // A soft shadow under the icon, as the boards' drop-shadow.
        let icon =
            container(self.icon(look, alpha, 76.0, 24.0, Vector::new(6.0, 6.0))).style(move |_| {
                container::Style {
                    shadow: Shadow {
                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.22 * alpha),
                        offset: Vector::new(0.0, 6.0),
                        blur_radius: 14.0,
                    },
                    border: Border {
                        radius: (76.0 * IOS_ICON_CORNER_RADIUS_FACTOR).into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }
            });
        let name_field = text_input("", &name)
            .on_input(Message::UpdateCustomName)
            .size(15)
            .font(INTER_SEMIBOLD)
            .line_height(LineHeight::Absolute(18.0.into()))
            .align_x(Center)
            .padding([9, 11])
            .width(260)
            .style(move |_, status| style::field(look, status));
        let ident = column![
            container(icon).padding(Padding {
                bottom: 4.0,
                ..Padding::ZERO
            }),
            name_field,
            words(format!("{id} · {version}"), appearance::TEXT_HELP, look.dim),
        ]
        .spacing(10)
        .align_x(Center);
        let who: Element<'_, Message> = match account {
            Some(email) => row![
                words(email.to_string(), appearance::TEXT, look.text),
                small(
                    look,
                    t!("change").into(),
                    None,
                    Some(Message::ChangeAccount)
                )
            ]
            .spacing(10)
            .align_y(Center)
            .into(),
            None => row![
                words(t!("not_signed_in"), appearance::TEXT, look.dim),
                small(
                    look,
                    t!("sign_in").into(),
                    None,
                    Some(Message::ChangeAccount)
                )
            ]
            .spacing(10)
            .align_y(Center)
            .into(),
        };
        let rows = column![
            setting(
                look,
                t!("options_auto_refresh"),
                Some(t!("options_auto_refresh_help").into()),
                switch(look, self.options.refresh, Message::ToggleRefresh)
            ),
            line(look),
            setting(look, t!("apple_id"), None, who),
        ];
        let rows = container(rows)
            .width(440)
            .padding(1)
            .style(move |_| style::group(look));
        container(column![ident, rows].spacing(22).align_x(Center))
            .center(Fill)
            .into()
    }

    /// Boards 8 and 9: every option, in two columns of groups that rise into place a row at a time.
    fn options(&self, look: Look, parts: Parts) -> Element<'_, Message> {
        let place = |k: usize, group: Element<'static, Message>| shift(parts.groups[k].1, group);
        let fade = |k: usize| look.fade(parts.groups[k].0);
        let left = column![
            place(0, self.app_group(fade(0), parts.groups[0].0)),
            place(1, self.entitlements_group(fade(1))),
            place(2, self.tweaks_group(fade(2))),
        ];
        let right = column![
            place(0, self.general_group(fade(0))),
            place(1, self.advanced_group(fade(1))),
            place(2, self.install_group(fade(2))),
        ];
        let columns = row![
            left.spacing(GAP).width(Fill),
            right.spacing(GAP).width(Fill)
        ]
        .spacing(GAP);
        let resting = parts.thumb * parts.hint * self.transition.map_or(0.0, |m| m.from);
        scrollable(container(columns).padding(Padding {
            right: GUTTER,
            ..Padding::ZERO
        }))
        .id(OPTIONS)
        .direction(scrollable::Direction::Vertical(style::scrollbar()))
        .style(move |_, status| style::scroll(look, status, parts.thumb, resting))
        .height(Fill)
        .into()
    }

    fn app_group(&self, look: Look, alpha: f32) -> Element<'static, Message> {
        let pkg = self.selected_package.as_ref();
        let value = |custom: &Option<String>, own: Option<String>| {
            custom.clone().or(own).unwrap_or_default()
        };
        let name = value(&self.options.custom_name, pkg.and_then(|p| p.get_name()));
        let id = value(
            &self.options.custom_identifier,
            pkg.and_then(|p| p.get_bundle_identifier()),
        );
        let version = value(
            &self.options.custom_version,
            pkg.and_then(|p| p.get_version()),
        );
        let top = row![
            self.icon(look, alpha, 52.0, 20.0, Vector::new(5.0, 5.0)),
            labelled(
                look,
                t!("options_name"),
                field(look, name, Message::UpdateCustomName)
            ),
        ]
        .spacing(10)
        .align_y(End)
        .padding(Padding {
            top: 12.0,
            left: 12.0,
            right: 12.0,
            bottom: 0.0,
        });
        let body = column![
            top,
            labelled(
                look,
                t!("options_identifier"),
                field(look, id, Message::UpdateCustomIdentifier)
            )
            .padding(Padding {
                top: 8.0,
                ..Padding::from([0, 12])
            }),
            labelled(
                look,
                t!("options_version"),
                field(look, version, Message::UpdateCustomVersion)
            )
            .padding(Padding {
                top: 8.0,
                bottom: 12.0,
                ..Padding::from([0, 12])
            }),
        ];
        group(look, t!("options_app"), body)
    }

    fn entitlements_group(&self, look: Look) -> Element<'static, Message> {
        let on = self.options.embedding.single_profile;
        let file = self
            .options
            .custom_entitlements
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let shown = file
            .clone()
            .unwrap_or_else(|| t!("options_no_entitlements").into());
        let row = row![
            symbol(Symbol::File, 16.0, look.dim),
            words(
                shown,
                appearance::TEXT,
                if on && file.is_some() {
                    look.text
                } else {
                    look.dim
                }
            )
            .width(Fill),
            small(
                look,
                String::new(),
                Some(Symbol::Plus),
                on.then_some(Message::SetCustomEntitlements)
            ),
            small(
                look,
                String::new(),
                Some(Symbol::Minus),
                (on && file.is_some()).then_some(Message::ClearCustomEntitlements)
            ),
        ]
        .spacing(8)
        .align_y(Center)
        .padding(Padding {
            top: 8.0,
            ..Padding::from([0, 12])
        });
        let note = container(note(look, t!("options_entitlements_warn"))).padding(Padding {
            top: 6.0,
            bottom: 10.0,
            ..Padding::from([0, 12])
        });
        group(look, t!("options_entitlements"), column![row, note])
    }

    fn tweaks_group(&self, look: Look) -> Element<'static, Message> {
        let tweaks = self.options.tweaks.clone().unwrap_or_default();
        let mut body = Column::new();
        if tweaks.is_empty() {
            body = body.push(
                container(note(look, t!("options_no_tweaks"))).padding(Padding {
                    top: 10.0,
                    bottom: 4.0,
                    ..Padding::from([0, 12])
                }),
            );
        }
        for (i, tweak) in tweaks.iter().enumerate() {
            let name = tweak
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            body = body.push(
                row![
                    symbol(Symbol::File, 16.0, look.dim),
                    words(name, appearance::TEXT, look.text).width(Fill),
                    small(
                        look,
                        String::new(),
                        Some(Symbol::Minus),
                        Some(Message::RemoveTweak(i))
                    ),
                ]
                .spacing(8)
                .align_y(Center)
                .padding(Padding {
                    top: 8.0,
                    ..Padding::from([0, 12])
                }),
            );
        }
        let add = row![
            small(
                look,
                t!("options_add_tweak").into(),
                Some(Symbol::Plus),
                Some(Message::AddTweak)
            ),
            small(
                look,
                t!("options_add_bundle").into(),
                Some(Symbol::Plus),
                Some(Message::AddBundle)
            ),
        ]
        .spacing(8)
        .padding(Padding {
            top: 8.0,
            bottom: 12.0,
            ..Padding::from([0, 12])
        });
        group(look, t!("options_tweaks"), body.push(add))
    }

    fn general_group(&self, look: Look) -> Element<'static, Message> {
        let f = &self.options.features;
        let ticks = [
            (
                t!("options_support_versions"),
                f.support_minimum_os_version,
                Message::ToggleMinimumOsVersion as fn(bool) -> Message,
            ),
            (
                t!("options_file_sharing"),
                f.support_file_sharing,
                Message::ToggleFileSharing,
            ),
            (
                t!("options_ipad_fullscreen"),
                f.support_ipad_fullscreen,
                Message::ToggleIpadFullscreen,
            ),
            (
                t!("options_game_mode"),
                f.support_game_mode,
                Message::ToggleGameMode,
            ),
            (
                t!("options_pro_motion"),
                f.support_pro_motion,
                Message::ToggleProMotion,
            ),
        ];
        group(look, t!("options_general"), ticked(look, ticks))
    }

    fn advanced_group(&self, look: Look) -> Element<'static, Message> {
        let o = &self.options;
        let ticks = [
            (
                t!("options_register_main_bundle"),
                o.embedding.single_profile,
                Message::ToggleSingleProfile as fn(bool) -> Message,
            ),
            (
                t!("options_liquid_glass"),
                o.features.support_liquid_glass,
                Message::ToggleLiquidGlass,
            ),
            (
                t!("options_ellekit"),
                o.features.support_ellekit,
                Message::ToggleElleKit,
            ),
            (
                t!("options_auto_refresh"),
                o.refresh,
                Message::ToggleRefresh,
            ),
        ];
        group(look, t!("options_advanced"), ticked(look, ticks))
    }

    fn install_group(&self, look: Look) -> Element<'static, Message> {
        let mode = |m: SignerInstallMode| match m {
            SignerInstallMode::Install => t!("install"),
            SignerInstallMode::Export => t!("export"),
        };
        let modes = [SignerInstallMode::Install, SignerInstallMode::Export].map(|m| {
            menu_row(
                look,
                mode(m).into(),
                None,
                m == self.options.install_mode,
                Message::UpdateInstallMode(m),
            )
        });
        let signings = [
            (
                SignerMode::Pem,
                t!("signing_apple_id"),
                t!("signing_apple_id_help"),
            ),
            (
                SignerMode::Adhoc,
                t!("signing_none"),
                t!("signing_none_help"),
            ),
            (
                SignerMode::None,
                t!("signing_keep"),
                t!("signing_keep_help"),
            ),
        ];
        let signing_name = signings
            .iter()
            .find(|s| s.0 == self.options.mode)
            .map(|s| s.1.clone())
            .unwrap_or_default();
        let signings = signings.map(|(m, name, help)| {
            menu_row(
                look,
                name.into(),
                Some(help.into()),
                m == self.options.mode,
                Message::UpdateSignerMode(m),
            )
        });
        let body = column![
            labelled(
                look,
                t!("options_mode"),
                self.select(
                    look,
                    Choice::Mode,
                    mode(self.options.install_mode).into(),
                    modes
                )
            )
            .padding(Padding {
                top: 8.0,
                ..Padding::from([0, 12])
            }),
            labelled(
                look,
                t!("options_signing"),
                self.select(look, Choice::Signing, signing_name.into(), signings)
            )
            .padding(Padding {
                top: 8.0,
                bottom: 12.0,
                ..Padding::from([0, 12])
            }),
        ];
        group(look, t!("options_install_group"), body)
    }

    /// A field you choose from, its menu 8 px above or below it.
    fn select<const N: usize>(
        &self,
        look: Look,
        choice: Choice,
        value: String,
        rows: [Element<'static, Message>; N],
    ) -> Element<'static, Message> {
        let open = self.menu == Some(choice);
        let field = button(
            row![
                words(value, appearance::TEXT, look.text).width(Fill),
                symbol(Symbol::Chev, 14.0, look.dim)
            ]
            .spacing(8)
            .height(Fill)
            .align_y(Center),
        )
        .width(Fill)
        .height(appearance::FIELD_H)
        .padding(Padding {
            left: 11.0,
            right: 10.0,
            ..Padding::ZERO
        })
        .style(move |_, status| style::select(look, open, status))
        .on_press(Message::Menu((!open).then_some(choice)));
        let menu = container(Column::from_iter(rows).spacing(2))
            .padding(6)
            .width(MENU_W)
            .style(move |_| style::menu_box(look, appearance::RADIUS_GROUP));
        popover(
            ringed(open, look, RADIUS, field),
            open.then(|| menu.into()),
            Align::Right,
            Message::Menu(None),
        )
    }

    fn buttons(&self, look: Look, has_device: bool) -> Element<'static, Message> {
        let (ready, label, mark) = match self.options.install_mode {
            SignerInstallMode::Install => (has_device, t!("install"), Symbol::Import),
            SignerInstallMode::Export => (true, t!("export"), Symbol::Share),
        };
        let main = |s: Symbol, label: String, ink: Color| {
            container(
                row![symbol(s, 16.0, ink), text(label).font(INTER_SEMIBOLD)]
                    .spacing(8)
                    .align_y(Center),
            )
            .center(Fill)
        };
        let back = button(main(Symbol::Back, t!("back").into(), look.text))
            .width(Fill)
            .height(appearance::MAIN_H)
            .padding(0)
            .style(move |_, status| style::secondary(look, status))
            .on_press(Message::Back);
        let ink = if ready {
            look.on_accent
        } else {
            look.on_accent.scale_alpha(0.4)
        };
        let install = button(main(mark, label.into(), ink))
            .width(Fill)
            .height(appearance::MAIN_H)
            .padding(0)
            .style(move |_, status| style::primary(look, status))
            .on_press_maybe(ready.then_some(Message::RequestInstallation));
        row![back, install].spacing(10).into()
    }
}

fn words<'a>(content: impl Into<String>, size: f32, color: Color) -> text::Text<'a> {
    text(content.into())
        .size(size)
        .color(color)
        .line_height(LINE)
}

/// An options group: its name, then its box.
fn group<'a>(
    look: Look,
    title: impl Into<String>,
    body: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        container(words(title, appearance::TEXT_HELP, look.dim).font(INTER_SEMIBOLD)).padding(
            Padding {
                left: 4.0,
                bottom: 6.0,
                ..Padding::ZERO
            }
        ),
        container(body)
            .width(Fill)
            .padding(1)
            .style(move |_| style::group(look)),
    ]
    .into()
}

fn line<'a>(look: Look) -> Element<'a, Message> {
    rule::horizontal(1)
        .style(move |_| style::divider(look))
        .into()
}

/// A setting's row: its name (and a line of help) on the left, its control on the right.
fn setting<'a>(
    look: Look,
    name: impl Into<String>,
    help: Option<String>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut names = column![words(name, appearance::TEXT, look.text)]
        .spacing(1)
        .width(Fill);
    if let Some(help) = help {
        names = names.push(words(help, appearance::TEXT_HELP, look.dim));
    }
    container(row![names, control.into()].spacing(12).align_y(Center))
        .padding([6, 12])
        .into()
}

/// Tick boxes, one to a row, with a line between rows.
fn ticked<const N: usize>(
    look: Look,
    ticks: [(std::borrow::Cow<'static, str>, bool, fn(bool) -> Message); N],
) -> Element<'static, Message> {
    let mut rows = Column::new();
    for (i, (name, on, message)) in ticks.into_iter().enumerate() {
        if i > 0 {
            rows = rows.push(line(look));
        }
        let row = row![tick(look, on), words(name, appearance::TEXT, look.text)]
            .spacing(9)
            .align_y(Center);
        rows = rows.push(
            button(container(row).height(Fill).align_y(Center))
                .width(Fill)
                .height(if i > 0 { 29 } else { 30 })
                .padding([0, 12])
                .style(move |_, status| style::bare(look, status))
                .on_press(message(!on)),
        );
    }
    rows.into()
}

fn labelled<'a>(
    look: Look,
    name: impl Into<String>,
    control: impl Into<Element<'a, Message>>,
) -> Column<'a, Message> {
    column![
        words(name, appearance::TEXT_HELP, look.dim).font(INTER_MEDIUM),
        control.into()
    ]
    .spacing(4)
}

fn field(look: Look, value: String, on_input: fn(String) -> Message) -> Element<'static, Message> {
    text_input("", &value)
        .on_input(on_input)
        .size(appearance::TEXT)
        .line_height(LineHeight::Absolute(16.0.into()))
        .padding([8, 11])
        .style(move |_, status| style::field(look, status))
        .into()
}

fn note<'a>(look: Look, words: impl Into<String>) -> text::Text<'a> {
    text(words.into())
        .size(appearance::TEXT_HELP)
        .color(look.dim)
        .line_height(1.4)
}

/// The small 28-point buttons; an empty label makes a square one for its symbol.
fn small(
    look: Look,
    label: String,
    mark: Option<Symbol>,
    message: Option<Message>,
) -> Element<'static, Message> {
    let ink = if message.is_some() {
        look.text
    } else {
        look.text.scale_alpha(0.4)
    };
    let square = label.is_empty();
    let mut inside = row![].spacing(6).align_y(Center);
    if let Some(mark) = mark {
        inside = inside.push(symbol(mark, 13.0, ink));
    }
    if !square {
        inside = inside.push(text(label).size(12.5).font(INTER_MEDIUM).line_height(LINE));
    }
    button(container(inside).center_y(Fill).center_x(if square {
        Fill
    } else {
        iced::Length::Shrink
    }))
    .height(appearance::SMALL_H)
    .width(if square {
        iced::Length::Fixed(appearance::SMALL_H)
    } else {
        iced::Length::Shrink
    })
    .padding(Padding::from([0.0, if square { 0.0 } else { 13.0 }]))
    .style(move |_, status| style::small(look, status))
    .on_press_maybe(message)
    .into()
}

/// A menu's row: its name, a line of help if it has one, and a tick when chosen.
fn menu_row(
    look: Look,
    name: String,
    help: Option<String>,
    chosen: bool,
    message: Message,
) -> Element<'static, Message> {
    let tall = help.is_some();
    let mut names = column![words(name, appearance::TEXT, look.text)].spacing(1);
    if let Some(help) = help {
        names = names.push(
            text(help)
                .size(appearance::TEXT_HELP)
                .color(look.dim)
                .line_height(1.35),
        );
    }
    let mut row = row![names.width(Fill)].align_y(Center);
    if chosen {
        row = row.push(symbol(Symbol::Check, 14.0, look.accent));
    }
    button(container(row).center_y(if tall { iced::Length::Shrink } else { Fill }))
        .width(Fill)
        .height(if tall {
            iced::Length::Shrink
        } else {
            iced::Length::Fixed(appearance::SQUARE)
        })
        .padding(if tall { [6, 9] } else { [0, 9] })
        .style(move |_, status| style::menu_row(look, chosen, status))
        .on_press(message)
        .into()
}

/// "More options" and "Fewer options" in one place, each with its arrow: one fades out as the other comes in.
fn more_label(look: Look, parts: Parts) -> Element<'static, Message> {
    let (more, fewer) = (
        t!("more_options").to_string(),
        t!("fewer_options").to_string(),
    );
    let (size, font) = (12.5, INTER_SEMIBOLD);
    let width = appearance::text_width(&more, size, font)
        .max(appearance::text_width(&fewer, size, font))
        + 5.0
        + 14.0;
    let turn = Rotation::Floating(Radians(parts.arrow_deg.to_radians()));
    let labels = move |ink: Color| {
        let one = |words: &str, alpha: f32| {
            let ink = ink.scale_alpha(alpha);
            container(
                row![
                    text(words.to_string()).size(size).font(font).color(ink),
                    symbol(Symbol::Chev, 14.0, ink).rotation(turn)
                ]
                .spacing(5)
                .align_y(Center),
            )
            .center(Fill)
        };
        stack![one(&more, parts.more_label), one(&fewer, parts.fewer_label)]
            .width(width)
            .height(26.5)
    };
    container(
        button(hover(labels(look.accent), labels(look.accent_hover)))
            .padding(0)
            .style(move |_, status| style::bare(look, status))
            .on_press(Message::MoreOptions),
    )
    .center_x(Fill)
    .into()
}

pub(crate) const IOS_ICON_CORNER_RADIUS_FACTOR: f32 = 0.225;
const IOS_ICON_EDGE: f32 = 1.528_665;
const IOS_ICON_SHOULDER: f32 = 0.631_493_8;
const IOS_ICON_KNEE: f32 = 0.074_911_39;
const IOS_ICON_CTRL_EDGE: f32 = 1.088_493;
const IOS_ICON_CTRL_SHOULDER: f32 = 0.868_406_95;
const IOS_ICON_CTRL_CURVE_OUTER: f32 = 0.372_823_83;
const IOS_ICON_CTRL_CURVE_INNER: f32 = 0.169_059_56;

pub(crate) fn icon_handle_from_bytes(data: &[u8]) -> Option<image::Handle> {
    icon_handle_from_image(::image::load_from_memory(data).ok()?)
}

fn icon_handle_from_path(path: &PathBuf) -> Option<image::Handle> {
    icon_handle_from_image(::image::open(path).ok()?)
}

fn icon_handle_from_image(image: ::image::DynamicImage) -> Option<image::Handle> {
    let mut pixels = image.to_rgba8();
    let (width, height) = pixels.dimensions();
    let mut mask = Mask::new(width, height)?;
    mask.fill_path(
        &ios_icon_mask(width as f32, height as f32)?,
        FillRule::Winding,
        true,
        Transform::identity(),
    );

    for (pixel, coverage) in pixels.chunks_exact_mut(4).zip(mask.data()) {
        pixel[3] = ((u16::from(pixel[3]) * u16::from(*coverage) + 127) / 255) as u8;
    }

    Some(image::Handle::from_rgba(width, height, pixels.into_raw()))
}

fn ios_icon_mask(width: f32, height: f32) -> Option<Path> {
    let radius = width.min(height) * IOS_ICON_CORNER_RADIUS_FACTOR;
    let mut path = PathBuilder::new();
    let tl = |x: f32, y: f32| (x * radius, y * radius);
    let tr = |x: f32, y: f32| (width - x * radius, y * radius);
    let br = |x: f32, y: f32| (width - x * radius, height - y * radius);
    let bl = |x: f32, y: f32| (x * radius, height - y * radius);

    let (x, y) = tl(IOS_ICON_EDGE, 0.0);
    path.move_to(x, y);

    let (x, y) = tr(IOS_ICON_EDGE, 0.0);
    path.line_to(x, y);
    let (x1, y1) = tr(IOS_ICON_CTRL_EDGE, 0.0);
    let (x2, y2) = tr(IOS_ICON_CTRL_SHOULDER, 0.0);
    let (x, y) = tr(IOS_ICON_SHOULDER, IOS_ICON_KNEE);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = tr(IOS_ICON_CTRL_CURVE_OUTER, IOS_ICON_CTRL_CURVE_INNER);
    let (x2, y2) = tr(IOS_ICON_CTRL_CURVE_INNER, IOS_ICON_CTRL_CURVE_OUTER);
    let (x, y) = tr(IOS_ICON_KNEE, IOS_ICON_SHOULDER);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = tr(0.0, IOS_ICON_CTRL_SHOULDER);
    let (x2, y2) = tr(0.0, IOS_ICON_CTRL_EDGE);
    let (x, y) = tr(0.0, IOS_ICON_EDGE);
    path.cubic_to(x1, y1, x2, y2, x, y);

    let (x, y) = br(0.0, IOS_ICON_EDGE);
    path.line_to(x, y);
    let (x1, y1) = br(0.0, IOS_ICON_CTRL_EDGE);
    let (x2, y2) = br(0.0, IOS_ICON_CTRL_SHOULDER);
    let (x, y) = br(IOS_ICON_KNEE, IOS_ICON_SHOULDER);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = br(IOS_ICON_CTRL_CURVE_INNER, IOS_ICON_CTRL_CURVE_OUTER);
    let (x2, y2) = br(IOS_ICON_CTRL_CURVE_OUTER, IOS_ICON_CTRL_CURVE_INNER);
    let (x, y) = br(IOS_ICON_SHOULDER, IOS_ICON_KNEE);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = br(IOS_ICON_CTRL_SHOULDER, 0.0);
    let (x2, y2) = br(IOS_ICON_CTRL_EDGE, 0.0);
    let (x, y) = br(IOS_ICON_EDGE, 0.0);
    path.cubic_to(x1, y1, x2, y2, x, y);

    let (x, y) = bl(IOS_ICON_EDGE, 0.0);
    path.line_to(x, y);
    let (x1, y1) = bl(IOS_ICON_CTRL_EDGE, 0.0);
    let (x2, y2) = bl(IOS_ICON_CTRL_SHOULDER, 0.0);
    let (x, y) = bl(IOS_ICON_SHOULDER, IOS_ICON_KNEE);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = bl(IOS_ICON_CTRL_CURVE_OUTER, IOS_ICON_CTRL_CURVE_INNER);
    let (x2, y2) = bl(IOS_ICON_CTRL_CURVE_INNER, IOS_ICON_CTRL_CURVE_OUTER);
    let (x, y) = bl(IOS_ICON_KNEE, IOS_ICON_SHOULDER);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = bl(0.0, IOS_ICON_CTRL_SHOULDER);
    let (x2, y2) = bl(0.0, IOS_ICON_CTRL_EDGE);
    let (x, y) = bl(0.0, IOS_ICON_EDGE);
    path.cubic_to(x1, y1, x2, y2, x, y);

    let (x, y) = tl(0.0, IOS_ICON_EDGE);
    path.line_to(x, y);
    let (x1, y1) = tl(0.0, IOS_ICON_CTRL_EDGE);
    let (x2, y2) = tl(0.0, IOS_ICON_CTRL_SHOULDER);
    let (x, y) = tl(IOS_ICON_KNEE, IOS_ICON_SHOULDER);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = tl(IOS_ICON_CTRL_CURVE_INNER, IOS_ICON_CTRL_CURVE_OUTER);
    let (x2, y2) = tl(IOS_ICON_CTRL_CURVE_OUTER, IOS_ICON_CTRL_CURVE_INNER);
    let (x, y) = tl(IOS_ICON_SHOULDER, IOS_ICON_KNEE);
    path.cubic_to(x1, y1, x2, y2, x, y);
    let (x1, y1) = tl(IOS_ICON_CTRL_SHOULDER, 0.0);
    let (x2, y2) = tl(IOS_ICON_CTRL_EDGE, 0.0);
    let (x, y) = tl(IOS_ICON_EDGE, 0.0);
    path.cubic_to(x1, y1, x2, y2, x, y);

    path.close();
    path.finish()
}

/// Clear of the list's scroll bar, on the right, as the options' columns are.
fn inset<'a>(part: Element<'a, Message>) -> Element<'a, Message> {
    container(part)
        .padding(Padding {
            right: GUTTER,
            ..Padding::ZERO
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn screen() -> PackageScreen {
        PackageScreen::new(None, SignerOptions::default())
    }

    #[test]
    fn click_during_transition_is_ignored() {
        let mut s = screen();
        let _ = s.update(Message::MoreOptions);
        let first = s.transition.map(|m| m.start);
        let _ = s.update(Message::MoreOptions);
        assert!(s.advanced);
        assert_eq!(s.transition.map(|m| m.start), first);
        // Once it has moved, Fewer options works, even while the scroll handle still shows.
        s.transition = s.transition.map(|m| Moving {
            start: m.start - Duration::from_secs_f32(motion::OPEN_LEN),
            ..m
        });
        let _ = s.update(Message::MoreOptions);
        assert!(!s.advanced);
        assert_eq!(s.transition.map(|m| m.direction), Some(Direction::Close));
    }

    #[test]
    fn reopen_scrolls_to_top() {
        let mut s = screen();
        let settle = |s: &mut PackageScreen| {
            let start = s.transition.map(|m| m.start).unwrap_or_else(Instant::now);
            let _ = s.update(Message::Frame(start + Duration::from_secs(5)));
        };
        assert_eq!(s.update(Message::MoreOptions).units(), 1);
        settle(&mut s);
        assert!(s.transition.is_none());
        assert_eq!(s.update(Message::MoreOptions).units(), 0);
        settle(&mut s);
        // Closed and still: the list isn't drawn, so the next one starts afresh, and is snapped to its top as well.
        assert!(s.parts().groups.iter().all(|g| g.0 == 0.0));
        assert_eq!(s.update(Message::MoreOptions).units(), 1);
    }
}
