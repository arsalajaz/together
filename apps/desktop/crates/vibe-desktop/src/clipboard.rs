//! The system's clipboard, which other apps can keep busy.

use gpui::{App, ClipboardItem};

/// Returns whether the text is on the clipboard now. The system does not say when it refused.
pub fn copy(text: &str, cx: &App) -> bool {
    #[cfg(feature = "synthetic")]
    if let Some(copied) = pretend::copy(text) {
        return copied;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    paste(cx).as_deref() == Some(text)
}

pub fn paste(cx: &App) -> Option<String> {
    #[cfg(feature = "synthetic")]
    if let Some(text) = pretend::paste() {
        return Some(text);
    }
    cx.read_from_clipboard().and_then(|item| item.text())
}

/// A clipboard for the walkthrough, which must not touch what somebody has copied.
#[cfg(feature = "synthetic")]
pub mod pretend {
    use parking_lot::Mutex;

    struct Clipboard {
        text: String,
        works: bool,
    }

    static CLIPBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

    /// From now on the app uses this one. `works`: whether something can be copied to it.
    pub fn hold(text: &str, works: bool) {
        *CLIPBOARD.lock() = Some(Clipboard {
            text: text.to_owned(),
            works,
        });
    }

    pub(super) fn copy(text: &str) -> Option<bool> {
        let mut clipboard = CLIPBOARD.lock();
        let clipboard = clipboard.as_mut()?;
        if clipboard.works {
            text.clone_into(&mut clipboard.text);
        }
        Some(clipboard.works)
    }

    pub fn paste() -> Option<String> {
        CLIPBOARD.lock().as_ref().map(|c| c.text.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn what_was_copied_can_be_pasted(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert!(copy("a link", cx));
            assert_eq!(paste(cx).as_deref(), Some("a link"));
        });
    }
}
