//! From the install page to its progress: an install waits for a sign-in when it needs an Apple ID, then runs
//! away from the window (install.rs) while the progress page shows its steps.
use std::sync::{Arc, Mutex, mpsc};

use iced::Task;
use rust_i18n::t;
use sidelight_utils::SignerMode;

use super::{Message, Screen, Sidelight, package, progress};
use crate::background::{Threads, run};

impl Sidelight {
    pub(super) fn on_install(&mut self, message: package::Message) -> Task<Message> {
        let Screen::Install(page) = &mut self.screen else {
            return Task::none();
        };
        let signed_in = self.store.as_ref().and_then(|s| s.selected_account());
        match message {
            package::Message::Back => Task::done(Message::Back),
            package::Message::ChangeAccount if signed_in.is_some() => {
                Task::done(Message::OpenSettings)
            }
            package::Message::ChangeAccount => self.open_login(),
            package::Message::RequestInstallation if page.selected_package.is_none() => {
                Task::none()
            }
            // Signing with an Apple ID needs one: the sign-in window first, then the install.
            package::Message::RequestInstallation
                if page.options.mode == SignerMode::Pem && signed_in.is_none() =>
            {
                self.install_after_sign_in = true;
                self.open_login()
            }
            package::Message::RequestInstallation => self.start_install(),
            message => page.update(message).map(Message::Install),
        }
    }

    pub(super) fn on_progress(&mut self, message: progress::Message) -> Task<Message> {
        let Screen::Progress(page) = &mut self.screen else {
            return Task::none();
        };
        let next = match message {
            progress::Message::Back => Task::done(Message::Back),
            // The app may now be kept for Auto Refresh.
            progress::Message::Finished => Task::done(Message::UpdateTray),
            message => page.update(message).map(Message::Progress),
        };
        if self.main_window.is_none() && self.let_go_of_package() {
            // An install ended with the window closed: its Finished won't reach the progress page now, so the
            // tray is brought up to date here.
            return Task::batch([next, Task::done(Message::UpdateTray)]);
        }
        next
    }

    /// The progress page in place of the install page (kept for Back), and the install on threads of its own.
    fn start_install(&mut self) -> Task<Message> {
        let Screen::Install(page) = &self.screen else {
            return Task::none();
        };
        let Some(app_file) = page.selected_package.clone() else {
            return Task::none();
        };
        let options = page.install_options();
        let (name, icon) = page.face();
        let device = self.selected_device.clone();
        let account = self
            .store
            .as_ref()
            .and_then(|s| s.selected_account().cloned());
        let mut store = self.store.clone();

        let (steps, step_by_step) = mpsc::channel();
        let shown = Arc::new(Mutex::new(step_by_step));
        let progress = progress::ProgressScreen::started(shown, name, icon, device.clone());
        if let Screen::Install(page) =
            std::mem::replace(&mut self.screen, Screen::Progress(progress))
        {
            self.install_page = Some(page);
        }

        // The install's result arrives as its last step, so the answer itself isn't kept.
        let _ = run(Threads::Many, move || async move {
            let installed = crate::install::run_installation(
                &app_file,
                device.as_ref(),
                &options,
                account.as_ref(),
                store.as_mut(),
                &steps,
            );
            let last = match installed.await {
                Ok(()) => (t!("progress_complete").to_string(), 100),
                Err(e) => (format!("Error: {e}"), -1),
            };
            let _ = steps.send(last);
        });
        Task::none()
    }
}
