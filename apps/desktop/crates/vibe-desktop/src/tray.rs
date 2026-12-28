//! The icon beside the clock on Windows, for as long as Vibe runs. A click opens the window, and
//! the menu can also quit. It belongs to a window that nobody sees, which hears as well when Vibe
//! is started once more.

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use windows::Win32::Foundation::{ERROR_INVALID_DATA, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_LARGE_ICON,
    NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_BALLOONUSERCLICK, NIN_SELECT, NINF_KEY, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, FindWindowW,
    GWLP_USERDATA, GetSystemMetrics, GetWindowLongPtrW, GetWindowThreadProcessId, HICON,
    LR_DEFAULTCOLOR, MF_SEPARATOR, MF_STRING, PostMessageW, RegisterClassW, RegisterWindowMessageW,
    SM_CXSMICON, SetForegroundWindow, SetMenuDefaultItem, SetWindowLongPtrW, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_CONTEXTMENU, WM_NULL, WNDCLASSW,
};
use windows::core::{Error, HSTRING, PCWSTR, Result, w};

const CLASS: PCWSTR = w!("VibeTray");
/// Something happened to the icon.
const FROM_ICON: u32 = WM_APP + 1;
/// Vibe was started once more.
const STARTED_AGAIN: u32 = WM_APP + 2;
/// The icon was chosen with the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// The program has no icon of its own to load.
static ICONS: &[u8] = include_bytes!("../../../packaging/Vibe.ico");

/// What somebody wants who used the icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Open,
    Quit,
}

/// Takes the icon away when it is dropped.
pub struct Tray {
    window: HWND,
    /// Also belongs to the window, until that is gone.
    state: *mut State,
}

struct State {
    wishes: UnboundedSender<Wish>,
    icon: HICON,
    name: String,
    /// What Windows says when the taskbar starts, also after it crashed. All icons are gone then.
    new_taskbar: u32,
}

impl Tray {
    pub fn new(label: Option<&str>) -> Result<(Self, UnboundedReceiver<Wish>)> {
        let (wishes, wished) = unbounded();
        let icon = icon()?;
        // SAFETY: the texts and the class outlive the calls. `state` is a box that only `drop`
        // takes back, after the window.
        let tray = unsafe {
            let program = GetModuleHandleW(None)?.into();
            // Fails the second time, when the class is there already.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(hear),
                hInstance: program,
                lpszClassName: CLASS,
                ..Default::default()
            });
            let window = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                &identity(label),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(program),
                None,
            )
            .inspect_err(|_| {
                let _ = DestroyIcon(icon);
            })?;
            let state = Box::into_raw(Box::new(State {
                wishes,
                icon,
                name: label.map_or("Vibe".into(), |label| format!("Vibe ({label})")),
                new_taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
            }));
            SetWindowLongPtrW(window, GWLP_USERDATA, state as isize);
            Self { window, state }
        };
        // SAFETY: made above.
        unsafe { &*tray.state }.add_to(tray.window)?;
        Ok((tray, wished))
    }

    /// Says something beside the clock for a moment.
    pub fn say(&self, title: &str, text: &str) {
        let mut data = about(self.window);
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME;
        fill(&mut data.szInfoTitle, title);
        fill(&mut data.szInfo, text);
        if tell(NIM_MODIFY, &data).is_err() {
            tracing::debug!("nothing can be said beside the clock");
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        let _ = tell(NIM_DELETE, &about(self.window));
        // SAFETY: the window was made on this thread, `HWND` keeps it here, and it is the only
        // other one that knows the state.
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.window);
            let state = Box::from_raw(self.state);
            let _ = DestroyIcon(state.icon);
        }
    }
}

impl State {
    fn add_to(&self, window: HWND) -> Result<()> {
        let mut data = about(window);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = FROM_ICON;
        data.hIcon = self.icon;
        fill(&mut data.szTip, &self.name);
        tell(NIM_ADD, &data)?;
        // Without it, the messages are those of Windows 95.
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        tell(NIM_SETVERSION, &data)
    }

    fn wish(&self, wish: Wish) {
        // Nobody listens any more once the app ends.
        let _ = self.wishes.unbounded_send(wish);
    }
}

/// Opens the window of a Vibe that runs already: the same program, with the same profile. Returns
/// whether there is one.
pub fn wake_another(label: Option<&str>) -> bool {
    // SAFETY: the texts outlive the calls, and a window that is gone meanwhile is an error.
    unsafe {
        let Ok(window) = FindWindowW(CLASS, &identity(label)) else {
            return false;
        };
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        // Only the program that somebody just started may bring a window to the front.
        let _ = AllowSetForegroundWindow(process);
        PostMessageW(Some(window), STARTED_AGAIN, WPARAM(0), LPARAM(0)).is_ok()
    }
}

/// What the window is called that nobody sees.
fn identity(label: Option<&str>) -> HSTRING {
    let program = std::env::current_exe().unwrap_or_default();
    format!("{}|{}", program.display(), label.unwrap_or_default()).into()
}

/// The app is not asked from in here, but told through the channel: it may be busy.
extern "system" fn hear(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: it is null or the state that `Tray::new` put there, and only this thread, which is
    // in here now, takes it away.
    let state = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref() };
    match (state, message) {
        (Some(state), STARTED_AGAIN) => state.wish(Wish::Open),
        (Some(state), FROM_ICON) => match lparam.0 as u32 & 0xffff {
            NIN_SELECT | NIN_KEYSELECT | NIN_BALLOONUSERCLICK => state.wish(Wish::Open),
            WM_CONTEXTMENU => {
                // Two signed numbers: a screen can be to the left of the first one.
                let (x, y) = (wparam.0 as i16, (wparam.0 >> 16) as i16);
                let wishes = state.wishes.clone();
                if let Some(wish) = ask(window, x.into(), y.into()) {
                    let _ = wishes.unbounded_send(wish);
                }
            }
            _ => {}
        },
        (Some(state), message) if message == state.new_taskbar => {
            if let Err(error) = state.add_to(window) {
                tracing::warn!(%error, "no icon beside the clock any more");
            }
        }
        // SAFETY: hands on exactly what came.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// Shows the menu, and returns when it is closed. Everything else goes on meanwhile.
fn ask(window: HWND, x: i32, y: i32) -> Option<Wish> {
    const OPEN: usize = 1;
    const QUIT: usize = 2;
    // SAFETY: the menu is made and destroyed here, and the window belongs to this thread.
    let chosen = unsafe {
        let menu = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(menu, MF_STRING, OPEN, w!("Open Vibe"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, QUIT, w!("Quit Vibe"));
        let _ = SetMenuDefaultItem(menu, OPEN as u32, 0);
        // Without these two, a click somewhere else does not close it.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, x, y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        chosen.0
    };
    match chosen as usize {
        OPEN => Some(Wish::Open),
        QUIT => Some(Wish::Quit),
        _ => None,
    }
}

fn about(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

fn tell(what: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> Result<()> {
    // SAFETY: `data` is as large as it says, and only read.
    unsafe { Shell_NotifyIconW(what, data) }.ok()
}

/// Leaves out what is too long. The last place stays zero.
fn fill(place: &mut [u16], text: &str) {
    let room = place.len() - 1;
    let mut filled = 0;
    for letter in text.chars() {
        let end = filled + letter.len_utf16();
        if end > room {
            return;
        }
        letter.encode_utf16(&mut place[filled..end]);
        filled = end;
    }
}

fn icon() -> Result<HICON> {
    // SAFETY: only reads a number.
    let width = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let picture = picture(ICONS, width).ok_or_else(|| Error::from(ERROR_INVALID_DATA))?;
    /// Of the format. There is no other one.
    const VERSION: u32 = 0x0003_0000;
    // SAFETY: Windows checks the picture itself, and copies what it needs.
    unsafe { CreateIconFromResourceEx(picture, true, VERSION, width, width, LR_DEFAULTCOLOR) }
}

/// The smallest picture in an `.ico` file that is not smaller than this.
fn picture(file: &[u8], width: i32) -> Option<&[u8]> {
    let number = |bytes: &[u8]| Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize);
    // The largest one, 256, does not fit into its byte and is a zero.
    let wide = |entry: &&[u8; 16]| {
        if entry[0] == 0 {
            256
        } else {
            i32::from(entry[0])
        }
    };
    let count = u16::from_le_bytes(file.get(4..6)?.try_into().ok()?);
    let entry = file
        .get(6..)?
        .as_chunks::<16>()
        .0
        .iter()
        .take(count.into())
        .filter(|entry| wide(entry) >= width)
        .min_by_key(wide)?;
    let (length, start) = (number(&entry[8..12])?, number(&entry[12..16])?);
    file.get(start..start.checked_add(length)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_size_of_the_icon_has_a_picture() {
        // A bitmap begins with the length of its header and its width, a PNG with its name.
        let width = |wanted| {
            let picture = picture(ICONS, wanted).unwrap();
            if picture.starts_with(b"\x89PNG") {
                256
            } else {
                u32::from_le_bytes(picture[4..8].try_into().unwrap())
            }
        };
        assert_eq!([16, 20, 28, 32, 65].map(width), [16, 20, 32, 32, 256]);
        assert_eq!(picture(ICONS, 257), None);
        assert_eq!(picture(&ICONS[..100], 256), None, "a file that breaks off");
        assert_eq!(picture(b"", 16), None);
    }

    #[test]
    fn a_long_text_ends_between_two_letters() {
        let mut place = [0; 5];
        fill(&mut place, "ab🎬🎬");
        assert_eq!(String::from_utf16_lossy(&place), "ab🎬\0");
    }
}
