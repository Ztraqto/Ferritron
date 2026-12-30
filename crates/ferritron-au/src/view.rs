//! The Cocoa editor of an Audio Unit: the view factory (objc/view_factory.m)
//! asks `ferritron_au_view` for a view; it is a container NSView in which the
//! plugin's own editor (`ferritron.view.v1`: web or GPU) opens.
//! The editor opens when the container enters the host's window.
//!
//! The container closes the editor when it goes away (dealloc) or when the
//! instance closes first; host resizes reach the editor and are saved with
//! the state (`ferritron.editor-size.v1`).

use crate::au::Unit;
use crate::sys::*;
use ferritron_core::abi::{ViewApi, ViewHost};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, OnceLock};

/// An open editor.
struct Editor {
    unit: Arc<Unit>,
    api: &'static ViewApi,
    /// The view returned to the host; the key in Unit::editor and EDITORS.
    container: usize,
    /// The inner view in which the editor opens.
    parent: usize,
    view: Cell<*mut c_void>,
    /// Whether open was called; never call it again.
    started: Cell<bool>,
    /// Close requested; wait for the outermost editor call to return.
    closed: Cell<bool>,
    /// Active editor calls; close when this reaches zero if requested.
    calls: Cell<u32>,
    host: ViewHost,
}

thread_local! {
    /// Editors by their container view. AppKit runs on the main thread.
    static EDITORS: RefCell<HashMap<usize, Rc<Editor>>> = RefCell::new(HashMap::new());
}

/// Where hosts find the view factory: this bundle and the class name.
pub(crate) fn cocoa_view_info() -> Option<AudioUnitCocoaViewInfo> {
    // <bundle>.component/Contents/MacOS/<binary> -> <bundle>.component
    let mut info: libc_dl::DlInfo = unsafe { std::mem::zeroed() };
    if unsafe { libc_dl::dladdr(cocoa_view_info as *const c_void, &mut info) } == 0
        || info.dli_fname.is_null()
    {
        return None;
    }
    let binary = std::path::PathBuf::from(
        unsafe { std::ffi::CStr::from_ptr(info.dli_fname) }
            .to_string_lossy()
            .into_owned(),
    );
    let bundle = binary.parent()?.parent()?.parent()?;
    let path = bundle.as_os_str().as_encoded_bytes();
    let url = unsafe {
        CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            path.as_ptr(),
            path.len() as isize,
            1,
        )
    };
    if url.is_null() {
        return None;
    }
    // Both are released by the host. The name comes from objc/view_factory.m:
    // calling it there is what links the class into the plugin.
    Some(AudioUnitCocoaViewInfo {
        mCocoaAUViewBundleLocation: url,
        mCocoaAUViewClass: [unsafe { ferritron_au_view_class_name() }],
    })
}

unsafe extern "C" {
    /// objc/view_factory.m: the view factory's class name (+1).
    fn ferritron_au_view_class_name() -> CFStringRef;
}

mod libc_dl {
    use std::ffi::{c_char, c_void};

    #[repr(C)]
    pub struct DlInfo {
        pub dli_fname: *const c_char,
        pub dli_fbase: *mut c_void,
        pub dli_sname: *const c_char,
        pub dli_saddr: *mut c_void,
    }

    unsafe extern "C" {
        pub fn dladdr(address: *const c_void, info: *mut DlInfo) -> i32;
    }
}

unsafe extern "C" fn host_get(ctx: *mut c_void, id: u32) -> f64 {
    let unit = unsafe { &*(ctx as *const Unit) };
    unsafe { (unit.api.get_param)(unit.core(), id) }
}

unsafe extern "C" fn host_begin(ctx: *mut c_void, id: u32) {
    unsafe { &*(ctx as *const Unit) }.notify(kAudioUnitEvent_BeginParameterChangeGesture, id);
}

unsafe extern "C" fn host_perform(ctx: *mut c_void, id: u32, normalized: f64) {
    unsafe { &*(ctx as *const Unit) }.edit(id, normalized);
}

unsafe extern "C" fn host_end(ctx: *mut c_void, id: u32) {
    unsafe { &*(ctx as *const Unit) }.notify(kAudioUnitEvent_EndParameterChangeGesture, id);
}

impl Editor {
    fn close_view(&self) {
        if self.closed.get() && self.calls.get() == 0 {
            let view = self.view.replace(std::ptr::null_mut());
            if !view.is_null() {
                let _ = catch_unwind(AssertUnwindSafe(|| unsafe { (self.api.close)(view) }));
            }
        }
    }

    /// Calls editor code, catches panics, and closes afterward if requested.
    fn call(&self, f: impl FnOnce()) {
        self.calls.set(self.calls.get() + 1);
        let _ = catch_unwind(AssertUnwindSafe(f));
        self.calls.set(self.calls.get() - 1);
        self.close_view();
    }
}

/// Closes an editor and forgets it.
fn close(editor: &Editor) {
    EDITORS.with(|e| e.borrow_mut().remove(&editor.container));
    let _ = editor.unit.editor.compare_exchange(
        editor.container as *mut c_void,
        std::ptr::null_mut(),
        SeqCst,
        SeqCst,
    );
    editor.closed.set(true);
    editor.close_view();
}

/// Closes the instance's editor, leaving its container empty.
/// Off the main thread, schedules closing there; an Arc keeps the Unit alive.
pub(crate) fn detach(unit: &Arc<Unit>) {
    let container = unit.editor.swap(std::ptr::null_mut(), SeqCst) as usize;
    if container == 0 {
        return;
    }
    let unit = unit.clone();
    let finish = move || {
        let editor = EDITORS.with(|e| e.borrow().get(&container).cloned());
        if let Some(editor) = editor.filter(|e| Arc::ptr_eq(&e.unit, &unit)) {
            close(&editor);
        }
    };
    if unsafe { pthread_main_np() } != 0 {
        finish();
    } else {
        on_main(Box::new(finish));
    }
}

fn resize_container(unit: &Unit, w: u32, h: u32) -> bool {
    let container = unit.editor.load(SeqCst) as *mut AnyObject;
    if container.is_null() {
        return false;
    }
    unsafe {
        let _: () = msg_send![container, setFrameSize: CGSize::new(w as f64, h as f64)];
    }
    true
}

unsafe extern "C" fn host_resize(ctx: *mut c_void, w: u32, h: u32) -> bool {
    resize_container(unsafe { &*ctx.cast::<Unit>() }, w, h)
}

pub(crate) fn restored(unit: &Unit) {
    let Some(sizes) = unit.size_api else { return };
    let (mut w, mut h) = (0, 0);
    if unsafe { (sizes.get)(unit.core(), &mut w, &mut h) } {
        resize_container(unit, w, h);
    }
}

#[repr(C)]
struct ObjcSuper {
    receiver: *mut AnyObject,
    superclass: *const AnyClass,
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_msgSendSuper();
}

extern "C-unwind" fn is_flipped(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::YES
}

/// AU and AUv3 hosts attach the returned container later. Web editors need
/// its window to exist before opening; moving between windows must not reopen.
extern "C-unwind" fn view_did_move_to_window(this: &AnyObject, _cmd: Sel) {
    unsafe {
        let _: () = msg_send![super(this, container_class().1), viewDidMoveToWindow];
        let window: *mut AnyObject = msg_send![this, window];
        if window.is_null() {
            return;
        }
    }
    let editor = EDITORS.with(|e| {
        e.borrow()
            .get(&(this as *const AnyObject as usize))
            .cloned()
    });
    let Some(editor) = editor else { return };
    if editor.closed.get() || editor.unit.editor.load(SeqCst) != editor.container as *mut c_void {
        return;
    }
    if editor.started.replace(true) {
        let frame: CGRect = unsafe { msg_send![this, frame] };
        tell_size(this, &editor, frame.size);
        return;
    }
    // Keep both the host callbacks and parent alive across reentrant open.
    let _container = unsafe { Retained::retain(this as *const AnyObject as *mut AnyObject) };
    let api = editor.api;
    let frame: CGRect = unsafe { msg_send![this, frame] };
    let w = (frame.size.width.round() as u32).clamp(api.min_width, api.max_width);
    let h = (frame.size.height.round() as u32).clamp(api.min_height, api.max_height);
    editor.call(|| {
        let view = unsafe { (api.open)(editor.parent as *mut c_void, &editor.host, w, h, 1.0) };
        if view.is_null() {
            ferritron_core::log!(
                "au",
                "the editor did not open: the host shows an empty view"
            );
        }
        editor.view.set(view);
    });
    if editor.closed.get() {
        return;
    }
    // open may request a host resize or restore state before returning.
    let frame: CGRect = unsafe { msg_send![this, frame] };
    tell_size(this, &editor, frame.size);
}

/// The host resized the view: the editor follows, within its limits, and the
/// size is saved.
extern "C-unwind" fn set_frame_size(this: &AnyObject, _cmd: Sel, size: CGSize) {
    unsafe {
        let _: () = msg_send![super(this, container_class().1), setFrameSize: size];
    }
    let editor = EDITORS.with(|e| {
        e.borrow()
            .get(&(this as *const AnyObject as usize))
            .cloned()
    });
    let Some(editor) = editor else {
        return;
    };
    let (w, h) = tell_size(this, &editor, size);
    if !editor.closed.get()
        && let Some(sizes) = editor.unit.size_api
    {
        unsafe { (sizes.set)(editor.unit.core(), w, h) };
    }
}

fn tell_size(this: &AnyObject, editor: &Editor, size: CGSize) -> (u32, u32) {
    let api = editor.api;
    let w = (size.width.round() as u32).clamp(api.min_width, api.max_width);
    let h = (size.height.round() as u32).clamp(api.min_height, api.max_height);
    let window: *mut AnyObject = unsafe { msg_send![this, window] };
    if !editor.closed.get() && !editor.view.get().is_null() && !window.is_null() {
        editor.call(|| unsafe { (api.set_size)(editor.view.get(), w, h, 1.0) });
    }
    (w, h)
}

extern "C-unwind" fn dealloc(this: &AnyObject, cmd: Sel) {
    let editor = EDITORS.with(|e| {
        e.borrow()
            .get(&(this as *const AnyObject as usize))
            .cloned()
    });
    if let Some(editor) = editor {
        close(&editor);
    }
    let sup = ObjcSuper {
        receiver: this as *const AnyObject as *mut AnyObject,
        superclass: container_class().1,
    };
    let send: unsafe extern "C" fn(*const ObjcSuper, Sel) =
        unsafe { std::mem::transmute(objc_msgSendSuper as unsafe extern "C" fn()) };
    unsafe { send(&sup, cmd) };
}

/// The container class of this copy of the adapter (the name includes a
/// function's address, so plugins never share it).
fn container_class() -> (&'static AnyClass, &'static AnyClass) {
    static CLASS: OnceLock<(&'static AnyClass, &'static AnyClass)> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let superclass = AnyClass::get(c"NSView").expect("AppKit is loaded");
        let name = CString::new(format!(
            "FerritronAUContainer{:x}",
            dealloc as *const () as usize
        ))
        .unwrap();
        let mut builder =
            ClassBuilder::new(&name, superclass).expect("the class name is unique to this library");
        unsafe {
            builder.add_method(
                sel!(isFlipped),
                is_flipped as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(setFrameSize:),
                set_frame_size as extern "C-unwind" fn(_, _, _),
            );
            builder.add_method(sel!(dealloc), dealloc as extern "C-unwind" fn(_, _));
            builder.add_method(
                sel!(viewDidMoveToWindow),
                view_did_move_to_window as extern "C-unwind" fn(_, _),
            );
        }
        (builder.register(), superclass)
    })
}

/// Called by the view factory: a new (autoreleased) view with the editor of `au`.
#[unsafe(no_mangle)]
pub extern "C" fn ferritron_au_view(au: AudioUnit, _size: CGSize) -> *mut AnyObject {
    catch_unwind(AssertUnwindSafe(|| make_view(au)))
        .ok()
        .flatten()
        .unwrap_or(std::ptr::null_mut())
}

fn make_view(au: AudioUnit) -> Option<*mut AnyObject> {
    let mut unit: *const Unit = std::ptr::null();
    let mut bytes = size_of::<*const Unit>() as u32;
    let status = unsafe {
        AudioUnitGetProperty(
            au,
            kFerritronProperty_Instance,
            kAudioUnitScope_Global,
            0,
            &mut unit as *mut *const Unit as *mut c_void,
            &mut bytes,
        )
    };
    let unit = if status == noErr {
        if unit.is_null() {
            return None;
        }
        unsafe {
            Arc::increment_strong_count(unit);
            Arc::from_raw(unit)
        }
    } else {
        return None;
    };
    let api = unit.view_api?;
    // One editor per instance: a new view replaces the old one's editor.
    detach(&unit);
    let (mut w, mut h) = (api.width, api.height);
    if let Some(sizes) = unit.size_api {
        let (mut sw, mut sh) = (0, 0);
        if unsafe { (sizes.get)(unit.core(), &mut sw, &mut sh) } {
            (w, h) = (
                sw.clamp(api.min_width, api.max_width),
                sh.clamp(api.min_height, api.max_height),
            );
        }
    }
    let frame = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64));
    let container: Retained<AnyObject> = unsafe {
        let allocated: Allocated<AnyObject> = msg_send![container_class().0, alloc];
        msg_send![allocated, initWithFrame: frame]
    };
    // The editor retains its parent, not the host's container.
    let parent: Retained<AnyObject> = unsafe {
        let allocated: Allocated<AnyObject> = msg_send![container_class().0, alloc];
        msg_send![allocated, initWithFrame: frame]
    };
    unsafe {
        let _: () = msg_send![&*parent, setAutoresizingMask: 2usize | 16];
        let _: () = msg_send![&*container, addSubview: &*parent];
    }
    let editor = Rc::new(Editor {
        unit: unit.clone(),
        api,
        container: &*container as *const AnyObject as usize,
        parent: &*parent as *const AnyObject as usize,
        view: Cell::new(std::ptr::null_mut()),
        started: Cell::new(false),
        closed: Cell::new(false),
        calls: Cell::new(0),
        host: ViewHost {
            // The unit itself: `InstanceHandle::for_shim_ctx` finds the instance by it.
            ctx: Arc::as_ptr(&unit) as *mut c_void,
            get_param: host_get,
            begin_edit: host_begin,
            perform_edit: host_perform,
            end_edit: host_end,
            request_resize: Some(host_resize),
        },
    });
    unit.editor.store(editor.container as *mut c_void, SeqCst);
    EDITORS.with(|e| e.borrow_mut().insert(editor.container, editor));
    Some(Retained::autorelease_return(container))
}
