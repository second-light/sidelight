use iced::Alignment::Center;
use iced::futures::SinkExt;
use iced::widget::{
    Space, button, column, container, image, operation, row, sensor, stack, text, text_input,
};
use iced::{Color, Element, Fill, Padding, Task, padding, window};
use plume_core::auth::{TwoFactorAction, TwoFactorMethod, TwoFactorRequest};
use plume_core::{AnisetteConfiguration, auth::Account};
use plume_store::{AccountStore, GsaAccount};
use rust_i18n::t;
use std::sync::mpsc as std_mpsc;

use crate::appearance::{self, INTER_SEMIBOLD, LINE, Look, balance, style};
use crate::screen::parts::{help, labelled, text_field};
use crate::screen::plain_error::{said, sign_in_error};

/// The fields' ids, to put the typing in them.
pub const EMAIL: &str = "login-email";
pub const PASSWORD: &str = "login-password";
const CODE: &str = "login-code";
const DIGITS: usize = 6;
/// The heading's words fit this width: the window less its sides and the heading's own.
const HEAD_W: f32 = 400.0 - 2.0 * 24.0 - 2.0 * 12.0;
/// The window's height; it grows past this only to fit a long message.
const HEIGHT: f32 = 360.0 + appearance::TITLE_BAR;
/// The page's top and bottom padding.
const TOP: f32 = appearance::PAGE_TOP + 8.0;
const BOTTOM: f32 = 16.0;

#[derive(Debug, Clone)]
pub enum Message {
    EmailChanged(String),
    PasswordChanged(String),
    LoginSubmit,
    LoginCancel,
    BodySized(iced::Size),
    LoginSuccess(GsaAccount),
    LoginFailed(String),
    TwoFactorCodeChanged(String),
    TwoFactorSubmit,
    TwoFactorCancel,
    SendCodeViaSms(u32),
    RequestTwoFactor {
        sms: bool,
        phones: Vec<(u32, String)>,
        error: Option<String>,
    },
}

pub struct LoginWindow {
    pub window_id: Option<window::Id>,
    email: String,
    password: String,
    two_factor_code: String,
    login_error: Option<String>,
    two_factor_error: Option<String>,
    is_logging_in: bool,
    show_two_factor: bool,
    two_factor_is_sms: bool,
    trusted_phones: Vec<(u32, String)>,
    two_factor_tx: Option<std_mpsc::Sender<Result<TwoFactorAction, String>>>,
    height: f32,
}

impl LoginWindow {
    pub fn new() -> (Self, Task<Message>) {
        // As the main window (on the Mac the page runs under the title bar), but closing it closes it.
        let (id, task) = window::open(window::Settings {
            size: iced::Size::new(400.0, HEIGHT),
            exit_on_close_request: true,
            ..crate::defaults::default_window_settings()
        });

        (
            Self {
                window_id: Some(id),
                email: String::new(),
                password: String::new(),
                two_factor_code: String::new(),
                login_error: None,
                two_factor_error: None,
                is_logging_in: false,
                show_two_factor: false,
                two_factor_is_sms: false,
                trusted_phones: Vec::new(),
                two_factor_tx: None,
                height: HEIGHT,
            },
            task.discard().chain(operation::focus(EMAIL)),
        )
    }

    pub fn window_id(&self) -> Option<window::Id> {
        self.window_id
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::EmailChanged(email) => {
                self.email = email;
                Task::none()
            }
            Message::PasswordChanged(password) => {
                self.password = password;
                Task::none()
            }
            Message::LoginSubmit => {
                if self.email.trim().is_empty() || self.password.is_empty() {
                    self.login_error = Some(t!("login_required").to_string());
                    return Task::none();
                }

                self.is_logging_in = true;
                self.show_two_factor = false;
                self.login_error = None;
                self.two_factor_error = None;
                let email = self.email.trim().to_string();
                let password = self.password.clone();
                self.password.clear();

                let (tx, rx) = std_mpsc::channel::<Result<TwoFactorAction, String>>();
                self.two_factor_tx = Some(tx);

                Task::run(Self::perform_login(email, password, rx), |msg| msg)
            }
            Message::RequestTwoFactor { sms, phones, error } => {
                self.show_two_factor = true;
                self.is_logging_in = false;
                self.two_factor_is_sms = sms;
                self.trusted_phones = phones;
                self.two_factor_code.clear();
                self.login_error = None;
                self.two_factor_error = error;
                operation::focus(CODE)
            }
            Message::LoginCancel => {
                if let Some(id) = self.window_id {
                    self.two_factor_tx = None;
                    window::close(id)
                } else {
                    Task::none()
                }
            }
            Message::LoginSuccess(account) => {
                self.login_error = None;
                let path = crate::defaults::get_data_path().join("accounts.json");

                if let Ok(mut store) = tokio::runtime::Runtime::new()
                    .unwrap()
                    .block_on(async { AccountStore::load(&Some(path.clone())).await })
                {
                    let _ = store.accounts_add_sync(account);
                }

                if let Some(id) = self.window_id {
                    self.two_factor_tx = None;
                    window::close(id)
                } else {
                    Task::none()
                }
            }
            // The sign-in has ended, so back to the first screen, where Next starts a new one
            Message::LoginFailed(error) => {
                self.is_logging_in = false;
                self.show_two_factor = false;
                self.two_factor_code.clear();
                self.two_factor_error = None;
                self.login_error = Some(error);
                self.two_factor_tx = None;
                Task::none()
            }
            // Taller only while the words need it: the body, the two gaps, the buttons and the padding.
            Message::BodySized(body) => {
                let height = (TOP + body.height + 2.0 * 12.0 + appearance::MAIN_H + BOTTOM)
                    .ceil()
                    .max(HEIGHT);
                match self.window_id {
                    Some(id) if height != self.height => {
                        self.height = height;
                        window::resize(id, iced::Size::new(400.0, height))
                    }
                    _ => Task::none(),
                }
            }
            Message::TwoFactorCodeChanged(code) => {
                self.two_factor_code = otp_digits(&code);
                self.two_factor_error = None;
                Task::none()
            }
            Message::TwoFactorSubmit => {
                let code = self.two_factor_code.clone();
                if code.len() != DIGITS || self.is_logging_in {
                    return Task::none();
                }

                if let Some(tx) = &self.two_factor_tx {
                    let _ = tx.send(Ok(TwoFactorAction::SubmitCode(code)));
                }
                self.is_logging_in = true;
                Task::none()
            }
            Message::SendCodeViaSms(phone_id) => {
                if let Some(tx) = &self.two_factor_tx {
                    let _ = tx.send(Ok(TwoFactorAction::SendSms(phone_id)));
                }
                self.two_factor_error = None;
                self.is_logging_in = true;
                Task::none()
            }
            Message::TwoFactorCancel => {
                if let Some(tx) = self.two_factor_tx.take() {
                    let _ = tx.send(Err("Cancelled".to_string()));
                }
                if let Some(id) = self.window_id {
                    window::close(id)
                } else {
                    Task::none()
                }
            }
        }
    }

    pub fn view(&self, look: Look) -> Element<'_, Message> {
        let (body, actions) = if self.show_two_factor {
            self.view_two_factor(look)
        } else {
            self.view_login(look)
        };
        let body = sensor(body)
            .on_show(Message::BodySized)
            .on_resize(Message::BodySized);
        let page = column![body, Space::new().height(Fill), actions].spacing(12);
        container(page)
            .padding(Padding::new(24.0).top(TOP).bottom(BOTTOM))
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                text_color: Some(look.text),
                background: Some(look.bg.into()),
                ..container::Style::default()
            })
            .into()
    }

    /// Sidelight's icon, the step's heading and its words, centred.
    fn head<'a>(look: Look, title: String, intro: String) -> Element<'a, Message> {
        static ICON: std::sync::LazyLock<image::Handle> = std::sync::LazyLock::new(|| {
            image::Handle::from_bytes(
                include_bytes!(
                    "../../../../../package/linux/icons/hicolor/128x128/apps/io.github.second-light.Sidelight.png"
                )
                .as_slice(),
            )
        });
        let intro = balance(&intro, HEAD_W, appearance::TEXT, appearance::INTER);
        container(
            column![
                container(image(ICON.clone()).width(52).height(52)).padding(padding::bottom(8)),
                text(title)
                    .size(appearance::TEXT_TITLE)
                    .font(INTER_SEMIBOLD)
                    .line_height(LINE),
                text(intro)
                    .size(appearance::TEXT)
                    .line_height(1.45)
                    .color(look.dim)
                    .align_x(Center),
            ]
            .spacing(4)
            .align_x(Center),
        )
        .padding(Padding::new(12.0).top(4.0).bottom(6.0))
        .center_x(Fill)
        .into()
    }

    /// Cancel and the step's own button across the window's foot.
    fn actions<'a>(
        look: Look,
        go: String,
        on_go: Option<Message>,
        on_cancel: Message,
    ) -> Element<'a, Message> {
        crate::screen::parts::choices(look, (t!("cancel").into(), on_cancel), (go, on_go))
    }

    fn error<'a>(look: Look, error: &Option<String>) -> Option<Element<'a, Message>> {
        error
            .as_ref()
            .map(|e| help(e.clone(), look.red).width(Fill).align_x(Center).into())
    }

    fn view_login(&self, look: Look) -> (Element<'_, Message>, Element<'_, Message>) {
        let field = |label: String,
                     id: &'static str,
                     hint: &str,
                     value: &str,
                     on_input: fn(String) -> Message| {
            let input = text_field(look, hint, value)
                .id(id)
                .secure(id == PASSWORD)
                .on_input(on_input)
                .on_submit_maybe((!self.is_logging_in).then_some(Message::LoginSubmit));
            labelled(look, label, appearance::field_ring(look, input))
        };
        let mut body = column![
            Self::head(
                look,
                t!("login_heading").into(),
                t!("login_only_set_to_fruit").into()
            ),
            field(
                t!("login_email").into(),
                EMAIL,
                "name@example.com",
                &self.email,
                Message::EmailChanged
            ),
            field(
                t!("login_password").into(),
                PASSWORD,
                "",
                &self.password,
                Message::PasswordChanged
            ),
        ]
        .spacing(12);
        if let Some(error) = Self::error(look, &self.login_error) {
            body = body.push(error);
        }
        let go = if self.is_logging_in {
            t!("login_loading")
        } else {
            t!("next")
        };
        (
            body.into(),
            Self::actions(
                look,
                go.into(),
                (!self.is_logging_in).then_some(Message::LoginSubmit),
                Message::LoginCancel,
            ),
        )
    }

    fn view_two_factor(&self, look: Look) -> (Element<'_, Message>, Element<'_, Message>) {
        let description = if self.two_factor_is_sms {
            t!("login_two_fa_sms_desc")
        } else {
            t!("login_two_fa_desc")
        };
        let mut body = column![
            Self::head(look, t!("login_two_fa").into(), description.into()),
            container(self.code(look)).padding(padding::top(14).bottom(6)),
        ]
        .spacing(12);
        if let Some(error) = Self::error(look, &self.two_factor_error) {
            body = body.push(error);
        }

        if !self.trusted_phones.is_empty() {
            let mut phones = row![help(t!("login_no_code"), look.dim)]
                .spacing(10)
                .align_y(Center);
            for (id, last_two) in &self.trusted_phones {
                let label = if last_two.is_empty() {
                    t!("login_send_sms").to_string()
                } else {
                    format!("{} \u{2022}\u{2022}{}", t!("login_send_sms"), last_two)
                };
                phones = phones.push(
                    button(container(text(label).size(12.5)).center_y(Fill))
                        .height(appearance::SMALL_H)
                        .padding([0, 12])
                        .style(move |_, status| style::small(look, status))
                        .on_press_maybe(
                            (!self.is_logging_in).then_some(Message::SendCodeViaSms(*id)),
                        ),
                );
            }
            // One phone sits beside the words; more go on to further lines rather than off the window's edge.
            body = body
                .push(container(phones.wrap().vertical_spacing(8).align_x(Center)).center_x(Fill));
        }

        let go = if self.is_logging_in {
            t!("login_verifying")
        } else {
            t!("login_verify")
        };
        let ready = self.two_factor_code.len() == DIGITS && !self.is_logging_in;
        (
            body.into(),
            Self::actions(
                look,
                go.into(),
                ready.then_some(Message::TwoFactorSubmit),
                Message::TwoFactorCancel,
            ),
        )
    }

    /// The code: six digits, each over its own short line, a dash after the third, no box. The line under the next
    /// one to fill in is the accent, with the caret over it. A field with every colour see-through lies over them,
    /// so typing, pasting and deleting work as in any field.
    fn code(&self, look: Look) -> Element<'_, Message> {
        const SLOT: f32 = 30.0;
        const HIGH: f32 = 38.0;
        let digits: Vec<char> = self.two_factor_code.chars().collect();
        let next = digits.len();
        let bar = |w: f32, h: f32, color: Color| {
            container(Space::new().width(w).height(h)).style(move |_| container::Style {
                background: Some(color.into()),
                border: iced::border::rounded(1.0),
                ..container::Style::default()
            })
        };
        let mut slots = row![]
            .spacing(10)
            .align_y(iced::alignment::Vertical::Bottom);
        for i in 0..DIGITS {
            if i == 3 {
                slots = slots.push(
                    container(bar(12.0, 2.0, look.dim)).padding(Padding::from([0, 2]).bottom(20)),
                );
            }
            let on = i == next;
            let mark: Element<'_, Message> = match digits.get(i) {
                Some(d) => text(d.to_string())
                    .size(SLOT)
                    .font(INTER_SEMIBOLD)
                    .line_height(1.0)
                    .into(),
                None if on => bar(2.0, 28.0, look.accent).into(),
                None => Space::new().into(),
            };
            slots = slots.push(column![
                container(mark)
                    .width(SLOT)
                    .height(HIGH)
                    .padding(padding::bottom(7))
                    .align_x(Center)
                    .align_bottom(HIGH),
                bar(SLOT, 2.0, if on { look.accent } else { look.dash }),
            ]);
        }
        let input = code_field(&self.two_factor_code, !self.is_logging_in);
        // Six slots and the dash, with the gaps between them.
        let wide = DIGITS as f32 * SLOT + 16.0 + DIGITS as f32 * 10.0;
        container(stack![
            slots,
            container(input).width(wide).center_y(HIGH + 2.0)
        ])
        .center_x(Fill)
        .into()
    }

    fn perform_login(
        email: String,
        password: String,
        two_factor_rx: std_mpsc::Receiver<Result<TwoFactorAction, String>>,
    ) -> impl iced::futures::Stream<Item = Message> {
        iced::stream::channel(
            10,
            move |mut output: futures::channel::mpsc::Sender<Message>| async move {
                let (bridge_tx, mut bridge_rx) = tokio::sync::mpsc::unbounded_channel::<Message>();
                let email_clone = email.clone();

                std::thread::spawn(move || {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .unwrap();

                    let anisette_config = AnisetteConfiguration::default()
                        .set_configuration_path(crate::defaults::get_data_path());

                    let account_result = rt.block_on(Account::login(
                        || Ok((email_clone.clone(), password.clone())),
                        |request: TwoFactorRequest| {
                            let phones = request
                                .trusted_phone_numbers
                                .iter()
                                .map(|p| (p.id, p.last_two_digits.clone()))
                                .collect();
                            let sms = request.method == TwoFactorMethod::Sms;
                            let error = request.error.as_ref().map(said);
                            let _ =
                                bridge_tx.send(Message::RequestTwoFactor { sms, phones, error });

                            match two_factor_rx.recv() {
                                Ok(result) => result,
                                Err(_) => Err("Two-factor authentication cancelled".to_string()),
                            }
                        },
                        anisette_config,
                    ));

                    let final_msg = match account_result {
                        Ok(account) => {
                            match rt.block_on(plume_store::account_from_session(
                                email_clone.clone(),
                                account,
                            )) {
                                Ok(gsa) => Message::LoginSuccess(gsa),
                                Err(e) => Message::LoginFailed(e.to_string()),
                            }
                        }
                        Err(e) => Message::LoginFailed(sign_in_error(&e)),
                    };
                    let _ = bridge_tx.send(final_msg);
                });

                while let Some(msg) = bridge_rx.recv().await {
                    let _ = output.send(msg).await;
                }
            },
        )
    }
}

/// The see-through field over the code's slots; Return verifies once six digits are in, while `ready`.
fn code_field<'a, R: iced::advanced::text::Renderer>(
    code: &str,
    ready: bool,
) -> text_input::TextInput<'a, Message, iced::Theme, R> {
    text_input("", code)
        .id(CODE)
        .on_input(Message::TwoFactorCodeChanged)
        .size(30)
        .padding(0)
        .style(|_, _| text_input::Style {
            background: Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            icon: Color::TRANSPARENT,
            placeholder: Color::TRANSPARENT,
            value: Color::TRANSPARENT,
            selection: Color::TRANSPARENT,
        })
        .on_submit_maybe((ready && code.len() == DIGITS).then_some(Message::TwoFactorSubmit))
}

/// What the code step keeps of what is typed or pasted: digits only, at most six.
pub fn otp_digits(input: &str) -> String {
    input
        .chars()
        .filter(char::is_ascii_digit)
        .take(DIGITS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::otp_digits;
    /// iced's stand-in renderer `()` exists only in debug builds, so release test runs leave this out.
    #[cfg(debug_assertions)]
    mod typing {
        use super::super::{LoginWindow, Message, code_field};
        use iced::advanced::widget::Tree;
        use iced::advanced::{Clipboard, Layout, Shell, clipboard, layout, mouse};
        use iced::keyboard::{self, Key, Location, Modifiers, key};
        use iced::{Event, Point, Rectangle, Size};

        struct Pasted;
        impl Clipboard for Pasted {
            fn read(&self, _: clipboard::Kind) -> Option<String> {
                Some("123 456".into())
            }
            fn write(&mut self, _: clipboard::Kind, _: String) {}
        }

        fn press(key: Key, modifiers: Modifiers, text: Option<&str>) -> Event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                modified_key: key.clone(),
                key,
                physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
                location: Location::Standard,
                modifiers,
                text: text.map(Into::into),
                repeat: false,
            })
        }

        /// The code step's own field, sent `events` as a window would, each change handed to the sign-in window.
        fn typed(events: &[Event]) -> String {
            let (mut window, _) = LoginWindow::new();
            let mut tree: Option<Tree> = None;
            let bounds = Size::new(256.0, 40.0);
            for event in events {
                let mut field: iced::Element<'_, Message, iced::Theme, ()> =
                    code_field(&window.two_factor_code, true).into();
                let tree = tree.get_or_insert_with(|| Tree::new(&field));
                tree.diff(&field);
                let node = field.as_widget_mut().layout(
                    tree,
                    &(),
                    &layout::Limits::new(Size::ZERO, bounds),
                );
                let mut messages = Vec::new();
                field.as_widget_mut().update(
                    tree,
                    event,
                    Layout::new(&node),
                    mouse::Cursor::Available(Point::new(10.0, 10.0)),
                    &(),
                    &mut Pasted,
                    &mut Shell::new(&mut messages),
                    &Rectangle::with_size(bounds),
                );
                drop(field);
                for message in messages {
                    let _ = window.update(message);
                }
            }
            window.two_factor_code
        }

        #[test]
        fn code_field_types_pastes_and_deletes() {
            let click = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
            let key = |c: &str| press(Key::Character(c.into()), Modifiers::default(), Some(c));
            let back = press(
                Key::Named(key::Named::Backspace),
                Modifiers::default(),
                None,
            );
            // As a window sends it: Command held, V, then Command let go.
            let held = |m: Modifiers| Event::Keyboard(keyboard::Event::ModifiersChanged(m));
            let paste = [
                click.clone(),
                held(Modifiers::COMMAND),
                press(Key::Character("v".into()), Modifiers::COMMAND, None),
                held(Modifiers::default()),
            ];
            let typing = [click, key("4"), key("8"), key("a"), key("1"), key("2")];
            assert_eq!(typed(&typing), "4812");
            assert_eq!(typed(&[&typing[..], &[back.clone()]].concat()), "481");
            assert_eq!(typed(&paste), "123456");
            assert_eq!(typed(&[&paste[..], &[back.clone()]].concat()), "12345");
            assert_eq!(
                typed(&[&paste[..], &[back, key("6"), key("7")]].concat()),
                "123456"
            );
        }
    }

    #[test]
    fn otp_digits_keeps_six_digits() {
        assert_eq!(otp_digits("123456"), "123456");
    }

    #[test]
    fn otp_digits_drops_spaces_and_dashes() {
        assert_eq!(otp_digits("123 456"), "123456");
        assert_eq!(otp_digits("123-456"), "123456");
    }

    #[test]
    fn otp_digits_caps_at_six() {
        assert_eq!(otp_digits("1234567"), "123456");
    }

    #[test]
    fn otp_digits_drops_letters() {
        assert_eq!(otp_digits("12a3"), "123");
    }
}
