//! The images of the message shown: those that came with it are read once it has been up for a
//! moment, those on the web only when asked for, as that tells the sender it was read.

use std::time::Duration;

use ratatui_image::picker::{Picker, ProtocolType};

use super::App;
use crate::mail::MessageRef;
use crate::settings::Images;
use crate::worker::{Arrived, Request};

/// How long a message is up before its images are read, so passing by it costs nothing.
const PASSING_BY: Duration = Duration::from_millis(250);

impl App {
    /// Has images drawn as the settings and the terminal allow.
    pub(super) fn set_up_pictures(&mut self) {
        let picker = picker(self.settings.read.images, self.graphics.as_ref());
        self.reader.pictures.draw_with(picker);
        self.reader.show_pictures(Vec::new());
        self.opening.unpictured_since = Some(std::time::Instant::now());
    }

    /// Reads the images that came with the message shown, once it has been up for a moment.
    pub(super) fn fetch_pictures_when_due(&mut self) {
        let shown = self.opening.unpictured_since;
        if shown.is_none_or(|shown| shown.elapsed() < PASSING_BY) {
            return;
        }
        self.opening.unpictured_since = None;
        let wanted = self.reader.pictures.unread();
        if let Some(message) = self.current_message().filter(|_| !wanted.is_empty()) {
            self.request("Reading images", Request::Pictures(message, wanted));
        }
    }

    /// Asks the web for the images the message points to.
    pub(super) fn load_remote_pictures(&mut self) {
        if !self.reader.pictures.can_draw() {
            self.error("No images are drawn here; B opens the message in the browser");
            return;
        }
        let wanted = self.reader.pictures.ask_for_remote();
        match self.current_message() {
            Some(message) if !wanted.is_empty() => {
                self.request("Loading images", Request::RemotePictures(message, wanted));
            }
            _ => self.error("No images to load from the web in this message"),
        }
    }

    /// Images that came with a message were read; those of one no longer shown are dropped.
    pub(super) fn pictures_arrived(&mut self, message: &MessageRef, arrived: Vec<Arrived>) {
        if self.opening.is_open(message) {
            self.reader.show_pictures(arrived);
        }
    }

    /// The web answered with images.
    pub(super) fn remote_pictures_arrived(&mut self, message: &MessageRef, arrived: Vec<Arrived>) {
        if arrived.is_empty() && self.opening.is_open(message) {
            self.error("None of the images could be loaded");
        }
        self.pictures_arrived(message, arrived);
    }
}

/// How to draw images on a terminal that does it as `graphics` says, `None` for not at all.
fn picker(images: Images, graphics: Option<&Picker>) -> Option<Picker> {
    let able = graphics.filter(|picker| picker.protocol_type() != ProtocolType::Halfblocks);
    match images {
        Images::Off => None,
        Images::Auto => able.cloned(),
        Images::Blocks => able.or(graphics).cloned(),
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::super::tests::{press, screen, settings, settle, spec};
    use super::*;
    use crate::demo::{self, Store, web};
    use crate::mail::Source;
    use crate::settings::Settings;
    use crate::worker::AccountSpec;

    /// The app with the demo's newsletter shown, on a terminal that only has colored blocks, once
    /// its images had time to arrive.
    fn newsletter(images: Images) -> (tempfile::TempDir, App) {
        let dir = tempfile::TempDir::new().expect("a temporary directory");
        let config = demo::create(dir.path(), Store::Maildir).expect("the demo");
        let account = AccountSpec {
            account: Some("work".into()),
            ..spec(config)
        };
        let mut settings: Settings = settings();
        settings.read.images = images;
        let mut app = App::new(&account, settings, None);
        app.graphics = Some(Picker::halfblocks());
        app.set_up_pictures();
        settle(&mut app);
        let newsletter = app.list.id_of("digest-41@nitidus.test");
        app.list.select(&newsletter.expect("the newsletter"));
        app.open_current();
        settle(&mut app);
        thread::sleep(PASSING_BY);
        app.housekeeping();
        settle(&mut app);
        (dir, app)
    }

    /// The port of the server the newsletter's logo is on.
    fn port(app: &App) -> u16 {
        let remote = app.reader.pictures.remote();
        let Some((_, Source::Remote(url))) = remote.first() else {
            panic!("an image on the web: {remote:?}");
        };
        let host = url.trim_start_matches("http://").split('/').next();
        let port = host.and_then(|host| host.rsplit(':').next());
        port.and_then(|port| port.parse().ok()).expect("a port")
    }

    /// How many cells of the screen are part of an image.
    fn drawn(app: &mut App) -> usize {
        screen(app).matches('▀').count()
    }

    #[test]
    fn an_image_that_came_along_is_drawn_without_asking_the_web_for_any() {
        let (_dir, mut app) = newsletter(Images::Blocks);
        let port = port(&app);

        let screen = screen(&mut app);

        assert!(
            screen.contains('▀') && screen.contains("Load 1 image"),
            "{screen}"
        );
        assert_eq!(web::asked(port), 0);
    }

    #[test]
    fn an_image_on_the_web_is_drawn_once_asked_for_and_the_tracker_never_is() {
        let (_dir, mut app) = newsletter(Images::Blocks);
        let port = port(&app);
        let before = drawn(&mut app);

        press(&mut app, ",");

        assert!(drawn(&mut app) > before);
        assert!(!screen(&mut app).contains("Load 1 image"));
        assert_eq!(web::asked(port), 1);
    }

    #[test]
    fn where_none_can_be_drawn_their_words_are_shown_and_nothing_is_read() {
        let (_dir, mut app) = newsletter(Images::Auto);

        let screen = screen(&mut app);

        assert!(screen.contains("▣ Readers per month"), "{screen}");
        assert!(!screen.contains("Load 1 image"), "{screen}");
        assert_eq!(app.reader.pictures.unread(), []);
    }

    #[test]
    fn an_image_makes_way_for_a_panel_and_comes_back() {
        let (_dir, mut app) = newsletter(Images::Blocks);
        let before = drawn(&mut app);

        press(&mut app, "?");
        let behind = drawn(&mut app);
        press(&mut app, "?");

        assert_eq!((behind, drawn(&mut app)), (0, before));
    }
}
