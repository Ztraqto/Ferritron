//! File dialogs for GPU editors (performance guide F7): the system's open, save and folder dialogs,
//! shown on a thread of their own so that the editor's window keeps running (a modal dialog on
//! the UI thread would call back into the editor while it is busy with the click that asked).
//! The answer arrives in a [`FileRequest`] the editor looks at when it draws; the editor is
//! redrawn when the answer is there. Windows (common item dialogs) and macOS (NSOpenPanel /
//! NSSavePanel, run on the main thread: the dialog's thread waits for it); elsewhere the answer is
//! "nothing chosen". `FERRITRON_GPU_DIALOG_ANSWER` (a path, or `cancel`) answers without a dialog,
//! for tests.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// What to ask: the title, the filters as `(name, extensions)` (`["aqp"]`; none: all files),
/// and for a save dialog the file name to suggest. `folder`: choose a folder (filters and `save`
/// are not used then).
#[derive(Clone, Debug, Default)]
pub struct FileDialog {
    pub title: String,
    pub filters: Vec<(String, Vec<String>)>,
    pub name: String,
    pub save: bool,
    pub folder: bool,
}

impl FileDialog {
    pub fn open(title: &str) -> Self {
        Self {
            title: title.to_string(),
            ..Default::default()
        }
    }

    pub fn save(title: &str, name: &str) -> Self {
        Self {
            title: title.to_string(),
            name: name.to_string(),
            save: true,
            ..Default::default()
        }
    }

    /// Choose a folder (an existing one, or one made in the dialog). Windows and macOS.
    pub fn folder(title: &str) -> Self {
        Self {
            title: title.to_string(),
            folder: true,
            ..Default::default()
        }
    }

    pub fn filter(mut self, name: &str, extensions: &[&str]) -> Self {
        self.filters.push((
            name.to_string(),
            extensions.iter().map(|e| e.to_string()).collect(),
        ));
        self
    }
}

/// A dialog that is open or has answered.
#[derive(Clone, Debug)]
pub struct FileRequest(Arc<Mutex<Option<Option<PathBuf>>>>);

impl FileRequest {
    /// The answer once the dialog closed: `Some(Some(path))`, or `Some(None)` when cancelled.
    /// Each answer is taken once.
    pub fn take(&self) -> Option<Option<PathBuf>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// The dialog has not answered yet (or its answer was taken).
    pub fn pending(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_none()
    }
}

/// Shows `dialog` on a thread of its own; `done` runs there after the answer is stored (the
/// view's redraw request).
pub(crate) fn ask(dialog: FileDialog, done: impl FnOnce() + Send + 'static) -> FileRequest {
    let slot = Arc::new(Mutex::new(None));
    let out = FileRequest(slot.clone());
    let answer_now = ferritron_core::util::dev_env_str("FERRITRON_GPU_DIALOG_ANSWER");
    let run = move || {
        let path = match answer_now {
            Some(a) => (a != "cancel").then(|| PathBuf::from(a)),
            None => platform::ask(&dialog),
        };
        *slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(path);
        done();
    };
    if std::thread::Builder::new()
        .name(ferritron_core::util::thread_name(
            "ferritron-file-dialog",
            "fr-d",
        ))
        .spawn(run)
        .is_err()
    {
        *out.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(None);
    }
    out
}

/// The double-null-terminated filter list of the Windows dialogs.
#[cfg_attr(not(windows), allow(dead_code))]
fn filter_list(filters: &[(String, Vec<String>)]) -> Vec<u16> {
    let mut text = String::new();
    for (label, exts) in filters {
        let pattern = if exts.is_empty() {
            "*.*".to_string()
        } else {
            exts.iter()
                .map(|e| format!("*.{e}"))
                .collect::<Vec<_>>()
                .join(";")
        };
        text.push_str(&format!("{label} ({pattern})\0{pattern}\0"));
    }
    if filters.is_empty() {
        text.push_str("All files (*.*)\0*.*\0");
    }
    text.push('\0');
    text.encode_utf16().collect()
}

#[cfg(windows)]
mod platform {
    use super::{FileDialog, filter_list};
    use std::ffi::c_void;
    use std::path::PathBuf;

    #[repr(C)]
    struct OpenFileNameW {
        struct_size: u32,
        owner: *mut c_void,
        instance: *mut c_void,
        filter: *const u16,
        custom_filter: *mut u16,
        max_custom_filter: u32,
        filter_index: u32,
        file: *mut u16,
        max_file: u32,
        file_title: *mut u16,
        max_file_title: u32,
        initial_dir: *const u16,
        title: *const u16,
        flags: u32,
        file_offset: u16,
        file_extension: u16,
        default_ext: *const u16,
        cust_data: isize,
        hook: *mut c_void,
        template_name: *const u16,
        reserved_ptr: *mut c_void,
        reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
        fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
    }

    const OFN_OVERWRITEPROMPT: u32 = 0x2;
    const OFN_NOCHANGEDIR: u32 = 0x8;
    const OFN_PATHMUSTEXIST: u32 = 0x800;
    const OFN_FILEMUSTEXIST: u32 = 0x1000;
    const OFN_EXPLORER: u32 = 0x80000;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn ask(d: &FileDialog) -> Option<PathBuf> {
        if d.folder {
            return folder::ask(d);
        }
        let filters = filter_list(&d.filters);
        let title = wide(&d.title);
        let ext = d.filters.first().and_then(|f| f.1.first()).map(|e| wide(e));
        let mut file = vec![0u16; 4096];
        for (slot, c) in file.iter_mut().zip(d.name.encode_utf16().take(4000)) {
            *slot = c;
        }
        let mut ofn = OpenFileNameW {
            struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            // The host's window, which has the editor in it (the click that asked made it the
            // foreground window).
            owner: unsafe { GetForegroundWindow() },
            instance: std::ptr::null_mut(),
            filter: filters.as_ptr(),
            custom_filter: std::ptr::null_mut(),
            max_custom_filter: 0,
            filter_index: 1,
            file: file.as_mut_ptr(),
            max_file: file.len() as u32,
            file_title: std::ptr::null_mut(),
            max_file_title: 0,
            initial_dir: std::ptr::null(),
            title: if d.title.is_empty() {
                std::ptr::null()
            } else {
                title.as_ptr()
            },
            flags: OFN_EXPLORER
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | if d.save {
                    OFN_OVERWRITEPROMPT
                } else {
                    OFN_FILEMUSTEXIST
                },
            file_offset: 0,
            file_extension: 0,
            default_ext: ext.as_ref().map_or(std::ptr::null(), |e| e.as_ptr()),
            cust_data: 0,
            hook: std::ptr::null_mut(),
            template_name: std::ptr::null(),
            reserved_ptr: std::ptr::null_mut(),
            reserved: 0,
            flags_ex: 0,
        };
        let ok = unsafe {
            if d.save {
                GetSaveFileNameW(&mut ofn)
            } else {
                GetOpenFileNameW(&mut ofn)
            }
        };
        if ok == 0 {
            return None;
        }
        let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
        Some(PathBuf::from(String::from_utf16_lossy(&file[..len])))
    }

    /// The folder dialog: the common item dialog (`IFileOpenDialog` with `FOS_PICKFOLDERS`), called
    /// through its COM vtable on this (the dialog's own) thread.
    mod folder {
        use super::{FileDialog, GetForegroundWindow, wide};
        use std::ffi::c_void;
        use std::path::PathBuf;

        #[repr(C)]
        struct Guid(u32, u16, u16, [u8; 8]);

        const CLSID_FILE_OPEN_DIALOG: Guid = Guid(
            0xdc1c_5a9c,
            0xe88a,
            0x4dde,
            [0xa5, 0xa1, 0x60, 0xf8, 0x2a, 0x20, 0xae, 0xf7],
        );
        const IID_IFILE_OPEN_DIALOG: Guid = Guid(
            0xd57c_7288,
            0xd4ad,
            0x4768,
            [0xbe, 0x02, 0x9d, 0x96, 0x95, 0x32, 0xd9, 0x60],
        );
        const COINIT_APARTMENTTHREADED: u32 = 0x2;
        const CLSCTX_INPROC_SERVER: u32 = 0x1;
        const FOS_NOCHANGEDIR: u32 = 0x8;
        const FOS_PICKFOLDERS: u32 = 0x20;
        const FOS_FORCEFILESYSTEM: u32 = 0x40;
        const SIGDN_FILESYSPATH: u32 = 0x8005_8000;
        // Vtable slots: IUnknown (0-2), IModalWindow::Show (3), then IFileDialog in declaration order.
        const RELEASE: usize = 2;
        const SHOW: usize = 3;
        const SET_OPTIONS: usize = 9;
        const GET_OPTIONS: usize = 10;
        const SET_TITLE: usize = 17;
        const GET_RESULT: usize = 20;
        /// IShellItem::GetDisplayName.
        const GET_DISPLAY_NAME: usize = 5;

        #[link(name = "ole32")]
        unsafe extern "system" {
            fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
            fn CoUninitialize();
            fn CoCreateInstance(
                clsid: *const Guid,
                outer: *mut c_void,
                context: u32,
                iid: *const Guid,
                out: *mut *mut c_void,
            ) -> i32;
            fn CoTaskMemFree(p: *mut c_void);
        }

        /// Method `index` of the COM object `this`, as the function type `F`.
        ///
        /// SAFETY: `this` is a live COM object, its vtable has slot `index`, and `F` is the
        /// `extern "system"` signature of that method.
        unsafe fn method<F: Copy>(this: *mut c_void, index: usize) -> F {
            unsafe {
                let vtable = *(this as *const *const *const c_void);
                std::mem::transmute_copy::<*const c_void, F>(&*vtable.add(index))
            }
        }

        type Release = unsafe extern "system" fn(*mut c_void) -> u32;

        pub fn ask(d: &FileDialog) -> Option<PathBuf> {
            // A thread of its own (see `ask` above): COM is this thread's to set up.
            let init = unsafe { CoInitializeEx(std::ptr::null_mut(), COINIT_APARTMENTTHREADED) };
            let mut dialog: *mut c_void = std::ptr::null_mut();
            let created = unsafe {
                CoCreateInstance(
                    &CLSID_FILE_OPEN_DIALOG,
                    std::ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &IID_IFILE_OPEN_DIALOG,
                    &mut dialog,
                )
            };
            let answer = if created >= 0 && !dialog.is_null() {
                let answer = show(dialog, d);
                unsafe { method::<Release>(dialog, RELEASE)(dialog) };
                answer
            } else {
                None
            };
            if init >= 0 {
                unsafe { CoUninitialize() };
            }
            answer
        }

        /// Shows the dialog (an IFileOpenDialog) and reads the chosen folder.
        fn show(dialog: *mut c_void, d: &FileDialog) -> Option<PathBuf> {
            unsafe {
                let mut options = 0u32;
                method::<unsafe extern "system" fn(*mut c_void, *mut u32) -> i32>(
                    dialog,
                    GET_OPTIONS,
                )(dialog, &mut options);
                let options = options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
                if method::<unsafe extern "system" fn(*mut c_void, u32) -> i32>(dialog, SET_OPTIONS)(
                    dialog, options,
                ) < 0
                {
                    return None;
                }
                let title = wide(&d.title);
                if !d.title.is_empty() {
                    method::<unsafe extern "system" fn(*mut c_void, *const u16) -> i32>(
                        dialog, SET_TITLE,
                    )(dialog, title.as_ptr());
                }
                // The host's window, which has the editor in it (as for the file dialogs).
                if method::<unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32>(
                    dialog, SHOW,
                )(dialog, GetForegroundWindow())
                    < 0
                {
                    return None; // cancelled (or failed)
                }
                let mut item: *mut c_void = std::ptr::null_mut();
                if method::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32>(
                    dialog, GET_RESULT,
                )(dialog, &mut item)
                    < 0
                    || item.is_null()
                {
                    return None;
                }
                let mut name: *mut u16 = std::ptr::null_mut();
                let got = method::<unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16) -> i32>(
                    item,
                    GET_DISPLAY_NAME,
                )(item, SIGDN_FILESYSPATH, &mut name);
                method::<Release>(item, RELEASE)(item);
                if got < 0 || name.is_null() {
                    return None;
                }
                let mut len = 0;
                while *name.add(len) != 0 {
                    len += 1;
                }
                let path = PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(
                    name, len,
                )));
                CoTaskMemFree(name as *mut c_void);
                Some(path)
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::FileDialog;
    use objc2::msg_send;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use std::ffi::{CStr, CString, c_void};
    use std::path::PathBuf;

    unsafe extern "C" {
        /// The main queue (`dispatch_get_main_queue()` is this object's address).
        static _dispatch_main_q: u8;
        fn dispatch_sync_f(
            queue: *const c_void,
            context: *mut c_void,
            work: extern "C" fn(*mut c_void),
        );
        fn pthread_main_np() -> i32;
    }

    /// NSModalResponseOK.
    const OK: isize = 1;

    /// What the main thread is asked and where it answers.
    struct Job<'a> {
        dialog: &'a FileDialog,
        answer: Option<PathBuf>,
    }

    /// Shows the panel on the main thread (AppKit's panels run only there) and waits for it.
    pub fn ask(d: &FileDialog) -> Option<PathBuf> {
        let mut job = Job {
            dialog: d,
            answer: None,
        };
        let context = &mut job as *mut Job as *mut c_void;
        if unsafe { pthread_main_np() } != 0 {
            run(context);
        } else {
            // SAFETY: `job` outlives the call: dispatch_sync_f returns after `run` has.
            unsafe { dispatch_sync_f(&raw const _dispatch_main_q as *const c_void, context, run) };
        }
        job.answer
    }

    fn ns_string(s: &str) -> *mut AnyObject {
        let c = CString::new(s.replace('\0', "")).unwrap_or_default();
        unsafe {
            msg_send![AnyClass::get(c"NSString").expect("Foundation"), stringWithUTF8String: c.as_ptr()]
        }
    }

    extern "C" fn run(context: *mut c_void) {
        let job = unsafe { &mut *(context as *mut Job) };
        let d = job.dialog;
        let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            autoreleasepool(|_| unsafe {
                let save = d.save && !d.folder;
                let class = AnyClass::get(if save { c"NSSavePanel" } else { c"NSOpenPanel" })?;
                let panel: *mut AnyObject = if save {
                    msg_send![class, savePanel]
                } else {
                    msg_send![class, openPanel]
                };
                let panel = panel.as_ref()?;
                if !d.title.is_empty() {
                    let _: () = msg_send![panel, setTitle: ns_string(&d.title)];
                    let _: () = msg_send![panel, setMessage: ns_string(&d.title)];
                }
                let exts: Vec<&String> = d.filters.iter().flat_map(|(_, e)| e.iter()).collect();
                if !exts.is_empty() && !d.folder {
                    let array: *mut AnyObject = msg_send![AnyClass::get(c"NSMutableArray")?, array];
                    for e in exts {
                        let _: () = msg_send![array, addObject: ns_string(e)];
                    }
                    let _: () = msg_send![panel, setAllowedFileTypes: array];
                }
                if d.folder {
                    let _: () = msg_send![panel, setCanChooseFiles: Bool::NO];
                    let _: () = msg_send![panel, setCanChooseDirectories: Bool::YES];
                    let _: () = msg_send![panel, setCanCreateDirectories: Bool::YES];
                    let _: () = msg_send![panel, setAllowsMultipleSelection: Bool::NO];
                } else if save {
                    if !d.name.is_empty() {
                        let _: () = msg_send![panel, setNameFieldStringValue: ns_string(&d.name)];
                    }
                    let _: () = msg_send![panel, setCanCreateDirectories: Bool::YES];
                } else {
                    let _: () = msg_send![panel, setCanChooseFiles: Bool::YES];
                    let _: () = msg_send![panel, setCanChooseDirectories: Bool::NO];
                    let _: () = msg_send![panel, setAllowsMultipleSelection: Bool::NO];
                }
                let response: isize = msg_send![panel, runModal];
                if response != OK {
                    return None;
                }
                let url: *mut AnyObject = msg_send![panel, URL];
                let url = url.as_ref()?;
                let path: *mut AnyObject = msg_send![url, path];
                let path = path.as_ref()?;
                let utf8: *const std::ffi::c_char = msg_send![path, UTF8String];
                (!utf8.is_null())
                    .then(|| PathBuf::from(CStr::from_ptr(utf8).to_string_lossy().into_owned()))
            })
        }));
        job.answer = answer.ok().flatten();
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::FileDialog;
    use std::path::PathBuf;

    /// No file dialog here yet.
    pub fn ask(_d: &FileDialog) -> Option<PathBuf> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_list_is_double_null_terminated() {
        let f = filter_list(&[("Preset".into(), vec!["aqp".into()])]);
        let s = String::from_utf16_lossy(&f);
        assert_eq!(s, "Preset (*.aqp)\0*.aqp\0\0");
    }

    #[test]
    fn a_folder_dialog_asks_for_a_folder() {
        let d = FileDialog::folder("Export");
        assert!(d.folder && !d.save);
        assert_eq!(d.title, "Export");
        assert!(!FileDialog::open("t").folder && !FileDialog::save("t", "a").folder);
    }

    /// Opens the system's folder dialog and answers it from another thread: OK (the folder it
    /// shows), then Cancel. Needs a desktop session: `cargo test -p ferritron-gpu-view --lib --
    /// --ignored folder_dialog_answers`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn the_folder_dialog_answers() {
        use std::ffi::c_void;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
            fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
        }
        let answer = |button: usize, title: &'static str| {
            std::thread::spawn(move || {
                let class: Vec<u16> = "#32770\0".encode_utf16().collect();
                let name: Vec<u16> = format!("{title}\0").encode_utf16().collect();
                for _ in 0..200 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    let hwnd = unsafe { FindWindowW(class.as_ptr(), name.as_ptr()) };
                    if !hwnd.is_null() {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        unsafe { PostMessageW(hwnd, 0x0111, button, 0) }; // WM_COMMAND IDOK / IDCANCEL
                        return true;
                    }
                }
                false
            })
        };
        let ok = answer(1, "Ferritron folder test OK");
        let chosen = platform::ask(&FileDialog::folder("Ferritron folder test OK"));
        assert!(ok.join().unwrap(), "the dialog was shown");
        let chosen = chosen.expect("OK answers the folder shown");
        assert!(chosen.is_dir(), "{chosen:?}");
        let cancel = answer(2, "Ferritron folder test Cancel");
        assert_eq!(
            platform::ask(&FileDialog::folder("Ferritron folder test Cancel")),
            None
        );
        assert!(cancel.join().unwrap());
    }

    #[test]
    fn an_answer_arrives_and_asks_for_a_redraw() {
        // SAFETY: tests in this binary do not read the variable concurrently with this one.
        unsafe { std::env::set_var("FERRITRON_GPU_DIALOG_ANSWER", "C:\\x\\a.aqp") };
        let (tx, rx) = std::sync::mpsc::channel();
        let r = ask(FileDialog::open("t"), move || tx.send(()).unwrap());
        rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(r.take(), Some(Some(PathBuf::from("C:\\x\\a.aqp"))));
        assert_eq!(r.take(), None, "taken once");
        unsafe { std::env::remove_var("FERRITRON_GPU_DIALOG_ANSWER") };
    }
}
