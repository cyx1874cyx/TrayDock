use std::cell::Cell;
use windows::core::{implement, PCWSTR, Result};
use windows::Win32::Foundation::{
    BOOL, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, POINTL, S_OK,
};
use windows::Win32::System::Com::{
    IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl, RegisterDragDrop,
    RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE,
    DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{
    BHID_DataObject, DragQueryFileW, IShellItem, SHCreateItemFromParsingName, HDROP,
};

pub trait DropTargetCallback {
    fn on_drag_over(&self, screen_x: i32, screen_y: i32) -> DROPEFFECT;
    fn on_drag_leave(&self);
    fn on_drop(&self, screen_x: i32, screen_y: i32, paths: Vec<String>);
}

#[implement(IDropTarget)]
struct NativeDropTarget {
    cb: Box<dyn DropTargetCallback>,
    has_files: Cell<bool>,
}

fn negotiate_effect(desired: DROPEFFECT, allowed: DROPEFFECT) -> DROPEFFECT {
    if desired == DROPEFFECT_NONE {
        return DROPEFFECT_NONE;
    }
    if (allowed.0 & desired.0) != 0 {
        desired
    } else if (allowed.0 & DROPEFFECT_MOVE.0) != 0 {
        DROPEFFECT_MOVE
    } else if (allowed.0 & DROPEFFECT_COPY.0) != 0 {
        DROPEFFECT_COPY
    } else if (allowed.0 & DROPEFFECT_LINK.0) != 0 {
        DROPEFFECT_LINK
    } else {
        DROPEFFECT_NONE
    }
}

impl IDropTarget_Impl for NativeDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let has_files = pdataobj.map(data_object_has_hdrop).unwrap_or(false);
        self.has_files.set(has_files);
        let allowed = if pdweffect.is_null() {
            DROPEFFECT_MOVE
        } else {
            unsafe { *pdweffect }
        };
        let effect = if has_files {
            negotiate_effect(self.cb.on_drag_over(pt.x, pt.y), allowed)
        } else {
            DROPEFFECT_NONE
        };
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = effect;
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let allowed = if pdweffect.is_null() {
            DROPEFFECT_MOVE
        } else {
            unsafe { *pdweffect }
        };
        let effect = if self.has_files.get() {
            negotiate_effect(self.cb.on_drag_over(pt.x, pt.y), allowed)
        } else {
            DROPEFFECT_NONE
        };
        if !pdweffect.is_null() {
            unsafe {
                *pdweffect = effect;
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        self.has_files.set(false);
        self.cb.on_drag_leave();
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Option<&IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let allowed = if pdweffect.is_null() {
            DROPEFFECT_MOVE
        } else {
            unsafe { *pdweffect }
        };
        self.has_files.set(false);
        let paths = pdataobj.map(extract_hdrop_paths).unwrap_or_default();
        self.cb.on_drag_leave();
        if !paths.is_empty() {
            self.cb.on_drop(pt.x, pt.y, paths);
            if !pdweffect.is_null() {
                unsafe {
                    *pdweffect = negotiate_effect(DROPEFFECT_MOVE, allowed);
                }
            }
        } else if !pdweffect.is_null() {
            unsafe {
                *pdweffect = DROPEFFECT_NONE;
            }
        }
        Ok(())
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn data_object_has_hdrop(obj: &IDataObject) -> bool {
    let fmt = hdrop_format();
    unsafe { obj.QueryGetData(&fmt).is_ok() }
}

fn extract_hdrop_paths(obj: &IDataObject) -> Vec<String> {
    let mut paths = Vec::new();
    let fmt = hdrop_format();
    unsafe {
        let Ok(mut medium) = obj.GetData(&fmt) else {
            return paths;
        };
        let hdrop = HDROP(medium.u.hGlobal.0);
        if !hdrop.0.is_null() {
            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    DragQueryFileW(hdrop, i, Some(&mut buf));
                    paths.push(String::from_utf16_lossy(&buf[..len as usize]));
                }
            }
        }
        windows::Win32::System::Ole::ReleaseStgMedium(&mut medium);
    }
    paths
}

pub fn register_drop_target(hwnd: HWND, cb: Box<dyn DropTargetCallback>) -> bool {
    let target: IDropTarget = NativeDropTarget {
        cb,
        has_files: Cell::new(false),
    }
    .into();
    unsafe { RegisterDragDrop(hwnd, &target).is_ok() }
}

pub fn revoke_drop_target(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}

pub fn effect_move() -> DROPEFFECT {
    DROPEFFECT_MOVE
}

pub fn effect_link() -> DROPEFFECT {
    DROPEFFECT_LINK
}

#[implement(IDropSource)]
struct NativeDropSource;

impl IDropSource_Impl for NativeDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> windows::core::HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> windows::core::HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Start a native Windows Shell OLE drag-and-drop operation for a file or folder.
/// Supports dropping onto Windows Desktop, Explorer windows, or other TrayDock folder icons.
pub fn start_shell_file_drag(path: &str) -> DROPEFFECT {
    let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let Ok(item): Result<IShellItem> =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
        else {
            return DROPEFFECT_NONE;
        };
        let Ok(data_obj): Result<IDataObject> = item.BindToHandler(None, &BHID_DataObject) else {
            return DROPEFFECT_NONE;
        };
        let source: IDropSource = NativeDropSource.into();
        let mut effect = DROPEFFECT_NONE;
        let _ = DoDragDrop(
            &data_obj,
            &source,
            DROPEFFECT_MOVE | DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        );
        effect
    }
}
