//! Pages that belong in the person's own browser.

use gpui::App;

pub fn open(page: &str, cx: &App) {
    #[cfg(feature = "synthetic")]
    if pretend::open(page) {
        return;
    }
    cx.open_url(page);
}

/// For the walkthrough, which must not open pages in the browser of whoever runs it.
#[cfg(feature = "synthetic")]
pub mod pretend {
    use parking_lot::Mutex;

    static OPENED: Mutex<Option<Vec<String>>> = Mutex::new(None);

    /// From now on, pages are only written down.
    pub fn hold() {
        *OPENED.lock() = Some(Vec::new());
    }

    /// What was opened since the last time this was asked.
    pub fn opened() -> Vec<String> {
        OPENED
            .lock()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub(super) fn open(page: &str) -> bool {
        let mut opened = OPENED.lock();
        let held = opened.as_mut().map(|opened| opened.push(page.to_owned()));
        held.is_some()
    }
}
