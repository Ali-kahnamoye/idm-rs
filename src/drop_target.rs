//! Custom OLE drop target for the IDM-RS window.
//!
//! egui/winit only accepts CF_HDROP (real files), so dragging a link out of Chrome or
//! Firefox (which arrives as text / UniformResourceLocatorW) was rejected. This module
//! replaces winit's drop target on our HWND and forwards every drop to the UI thread
//! through an mpsc channel: file paths, plain text, URL formats — whatever is offered.

#![allow(non_snake_case, non_upper_case_globals)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;

use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Foundation::{BOOL, HWND, POINTL};
use windows_sys::Win32::System::Com::{
    IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL,
};
use windows_sys::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::{
    CF_HDROP, CF_UNICODETEXT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop,
};
use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

use crate::util;

pub enum DropMsg {
    Hover(bool),
    Drop { paths: Vec<String>, urls: Vec<String> },
}

const S_OK: HRESULT = 0;
const E_NOINTERFACE: HRESULT = 0x8000_4002u32 as i32;

const IID_IDROP_TARGET: GUID = GUID {
    data1: 0x0000_0122,
    data2: 0,
    data3: 0,
    data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46],
};
const IID_IUNKNOWN: GUID = GUID {
    data1: 0,
    data2: 0,
    data3: 0,
    data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46],
};

#[repr(C)]
struct IUnknownVtbl {
    QueryInterface:
        unsafe extern "system" fn(This: *mut c_void, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT,
    AddRef: unsafe extern "system" fn(This: *mut c_void) -> u32,
    Release: unsafe extern "system" fn(This: *mut c_void) -> u32,
}

#[repr(C)]
struct IDataObjectVtbl {
    parent: IUnknownVtbl,
    GetData: unsafe extern "system" fn(
        This: *mut c_void,
        fmt: *const FORMATETC,
        medium: *mut STGMEDIUM,
    ) -> HRESULT,
}

#[repr(C)]
struct IDropTargetVtbl {
    parent: IUnknownVtbl,
    DragEnter: unsafe extern "system" fn(
        This: *mut c_void,
        data: *const IDataObject,
        keys: u32,
        pt: *const POINTL,
        effect: *mut u32,
    ) -> HRESULT,
    DragOver: unsafe extern "system" fn(
        This: *mut c_void,
        keys: u32,
        pt: *const POINTL,
        effect: *mut u32,
    ) -> HRESULT,
    DragLeave: unsafe extern "system" fn(This: *mut c_void) -> HRESULT,
    Drop: unsafe extern "system" fn(
        This: *mut c_void,
        data: *const IDataObject,
        keys: u32,
        pt: *const POINTL,
        effect: *mut u32,
    ) -> HRESULT,
}

#[repr(C)]
struct DropTarget {
    vtbl: *const IDropTargetVtbl,
    refs: AtomicUsize,
    tx: Sender<DropMsg>,
}

unsafe fn target<'a>(this: *mut c_void) -> &'a DropTarget {
    &*(this as *const DropTarget)
}

fn same_guid(a: &GUID, b: &GUID) -> bool {
    a.data1 == b.data1
        && a.data2 == b.data2
        && a.data3 == b.data3
        && a.data4 == b.data4
}

unsafe extern "system" fn query_interface(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if riid.is_null() || ppv.is_null() {
        return E_NOINTERFACE;
    }
    let g = &*riid;
    if same_guid(g, &IID_IDROP_TARGET) || same_guid(g, &IID_IUNKNOWN) {
        *ppv = this;
        add_ref(this);
        S_OK
    } else {
        *ppv = std::ptr::null_mut();
        E_NOINTERFACE
    }
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    let t = target(this);
    t.refs.fetch_add(1, Ordering::Relaxed) as u32 + 1
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    let t = target(this);
    let prev = t.refs.fetch_sub(1, Ordering::Release);
    prev.saturating_sub(1) as u32
}

unsafe extern "system" fn drag_enter(
    this: *mut c_void,
    _data: *const IDataObject,
    _keys: u32,
    _pt: *const POINTL,
    effect: *mut u32,
) -> HRESULT {
    let t = target(this);
    let _ = t.tx.send(DropMsg::Hover(true));
    if !effect.is_null() {
        *effect = DROPEFFECT_COPY;
    }
    S_OK
}

unsafe extern "system" fn drag_over(
    this: *mut c_void,
    _keys: u32,
    _pt: *const POINTL,
    effect: *mut u32,
) -> HRESULT {
    let _ = this;
    if !effect.is_null() {
        *effect = DROPEFFECT_COPY;
    }
    S_OK
}

unsafe extern "system" fn drag_leave(this: *mut c_void) -> HRESULT {
    let t = target(this);
    let _ = t.tx.send(DropMsg::Hover(false));
    S_OK
}

unsafe fn get_medium(data: *const IDataObject, cf: u16) -> Option<STGMEDIUM> {
    let fmt = FORMATETC {
        cfFormat: cf,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT,
        lindex: -1,
        tymed: TYMED_HGLOBAL as u32,
    };
    let mut medium: STGMEDIUM = std::mem::zeroed();
    // `data` is the COM interface pointer: its first word is the vtable pointer.
    let vtbl = *(data as *const *const IDataObjectVtbl);
    let get_data = (*vtbl).GetData;
    let hr = get_data(data as *mut c_void, &fmt, &mut medium);
    if hr >= 0 {
        Some(medium)
    } else {
        None
    }
}

unsafe fn hglobal_bytes(m: &STGMEDIUM) -> Option<Vec<u8>> {
    let h = m.u.hGlobal;
    if h.is_null() {
        return None;
    }
    let p = GlobalLock(h) as *const u8;
    if p.is_null() {
        return None;
    }
    let n = GlobalSize(h);
    if n == 0 {
        GlobalUnlock(h);
        return None;
    }
    let v = std::slice::from_raw_parts(p, n).to_vec();
    GlobalUnlock(h);
    Some(v)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn clipboard_format(name: &str) -> u16 {
    let w = wide(name);
    unsafe { RegisterClipboardFormatW(w.as_ptr()) as u16 }
}

fn decode_drop_text(bytes: &[u8]) -> String {
    // UTF-16LE is common for CF_UNICODETEXT and UniformResourceLocatorW.
    let looks_utf16 = bytes.len() >= 2
        && bytes.len() % 2 == 0
        && bytes.chunks_exact(2).filter(|c| c[1] == 0).count() >= bytes.len() / 4;
    let mut s = if looks_utf16 {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        util::decode_text(bytes).unwrap_or_default()
    };
    if let Some(i) = s.find('\0') {
        s.truncate(i);
    }
    s
}

unsafe extern "system" fn on_drop(
    this: *mut c_void,
    data: *const IDataObject,
    _keys: u32,
    _pt: *const POINTL,
    effect: *mut u32,
) -> HRESULT {
    let t = target(this);
    let mut paths: Vec<String> = Vec::new();
    let mut urls: Vec<String> = Vec::new();

    if !data.is_null() {
        if let Some(mut m) = get_medium(data, CF_HDROP) {
            let hdrop = m.u.hGlobal as HDROP;
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0) as usize;
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, buf.as_mut_ptr(), (len + 1) as u32);
                let s = String::from_utf16_lossy(&buf[..len]);
                if !s.is_empty() {
                    paths.push(s);
                }
            }
            ReleaseStgMedium(&mut m);
        }

        let mut formats: Vec<u16> = vec![CF_UNICODETEXT as u16];
        for name in [
            "UniformResourceLocatorW",
            "UniformResourceLocator",
            "text/uri-list",
            "text/x-moz-url",
            "text/plain",
        ] {
            let cf = clipboard_format(name);
            if cf != 0 {
                formats.push(cf);
            }
        }
        for cf in formats {
            if let Some(mut m) = get_medium(data, cf) {
                if let Some(bytes) = hglobal_bytes(&m) {
                    let text = decode_drop_text(&bytes);
                    for u in util::extract_urls(&text) {
                        if !urls.contains(&u) {
                            urls.push(u);
                        }
                    }
                }
                ReleaseStgMedium(&mut m);
            }
        }
    }

    let got_any = !paths.is_empty() || !urls.is_empty();
    if !effect.is_null() {
        *effect = if got_any {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
    }
    let _ = t.tx.send(DropMsg::Drop { paths, urls });
    let _ = t.tx.send(DropMsg::Hover(false));
    S_OK
}

static VTBL: IDropTargetVtbl = IDropTargetVtbl {
    parent: IUnknownVtbl {
        QueryInterface: query_interface,
        AddRef: add_ref,
        Release: release,
    },
    DragEnter: drag_enter,
    DragOver: drag_over,
    DragLeave: drag_leave,
    Drop: on_drop,
};

/// Replace the drop target of the main IDM-RS window. Must be called on the UI thread
/// after the window exists (OLE is already initialised there by winit).
pub fn install(tx: Sender<DropMsg>) -> bool {
    unsafe {
        let title = wide("IDM-RS — Download Manager");
        let hwnd: HWND = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd == 0 {
            return false;
        }
        // winit registers its own CF_HDROP-only handler; replace it.
        RevokeDragDrop(hwnd);
        let boxed = Box::new(DropTarget {
            vtbl: &VTBL as *const IDropTargetVtbl,
            refs: AtomicUsize::new(1),
            tx,
        });
        let ptr = Box::into_raw(boxed) as *mut c_void;
        let hr = RegisterDragDrop(hwnd, ptr as IDropTarget);
        if hr >= 0 {
            true
        } else {
            // Undo the leak if registration failed.
            std::mem::drop(Box::from_raw(ptr as *mut DropTarget));
            false
        }
    }
}
