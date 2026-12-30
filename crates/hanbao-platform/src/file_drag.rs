//! Native Win32 OLE drag-out for one or more shelf files (`CF_HDROP`, copy-only).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::{implement, Error, Result, HRESULT};
use windows::Win32::Foundation::{
    GlobalFree, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC,
    E_NOTIMPL, OLE_E_ADVISENOTSUPPORTED, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{
    IDataObject, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, DVASPECT_CONTENT, FORMATETC,
    STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, DROPEFFECT,
    DROPEFFECT_COPY,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::DROPFILES;

const CF_HDROP_FMT: u16 = 15;

fn build_hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    let header_len = std::mem::size_of::<DROPFILES>();
    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        wide.extend(OsStr::new(p).encode_wide());
        wide.push(0);
    }
    wide.push(0); // double NUL terminator

    let mut bytes = vec![0u8; header_len + wide.len() * 2];
    let header = DROPFILES {
        pFiles: header_len as u32,
        pt: Default::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&header as *const DROPFILES).cast::<u8>(),
            bytes.as_mut_ptr(),
            header_len,
        );
        std::ptr::copy_nonoverlapping(
            wide.as_ptr().cast::<u8>(),
            bytes.as_mut_ptr().add(header_len),
            wide.len() * 2,
        );
    }
    bytes
}

#[implement(IDataObject)]
struct HdropDataObject {
    bytes: Vec<u8>,
}

impl HdropDataObject {
    fn hdrop_format() -> FORMATETC {
        FORMATETC {
            cfFormat: CF_HDROP_FMT,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    fn matches(fmt: *const FORMATETC) -> bool {
        if fmt.is_null() {
            return false;
        }
        let f = unsafe { &*fmt };
        f.cfFormat == CF_HDROP_FMT
            && (f.tymed & TYMED_HGLOBAL.0 as u32) != 0
            && (f.dwAspect == DVASPECT_CONTENT.0)
    }

    fn alloc_hglobal(&self) -> Result<STGMEDIUM> {
        unsafe {
            let hglobal = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, self.bytes.len())?;
            let ptr = GlobalLock(hglobal);
            if ptr.is_null() {
                let _ = GlobalFree(hglobal);
                return Err(Error::from_win32());
            }
            std::ptr::copy_nonoverlapping(self.bytes.as_ptr(), ptr.cast::<u8>(), self.bytes.len());
            let _ = GlobalUnlock(hglobal);
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 { hGlobal: hglobal },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            })
        }
    }
}

impl IDataObject_Impl for HdropDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> Result<STGMEDIUM> {
        if !HdropDataObject::matches(pformatetcin) {
            return Err(Error::from_hresult(DV_E_FORMATETC));
        }
        self.alloc_hglobal()
    }

    fn GetDataHere(&self, _pformatetc: *const FORMATETC, _pmedium: *mut STGMEDIUM) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        if HdropDataObject::matches(pformatetc) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        if !pformatetcout.is_null() {
            unsafe {
                *pformatetcout = HdropDataObject::hdrop_format();
            }
        }
        S_OK
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: windows::Win32::Foundation::BOOL,
    ) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }

    fn EnumFormatEtc(&self, _dwdirection: u32) -> Result<IEnumFORMATETC> {
        Err(Error::from_hresult(E_NOTIMPL))
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: Option<&windows::Win32::System::Com::IAdviseSink>,
    ) -> Result<u32> {
        Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
    }

    fn DUnadvise(&self, _dwconnection: u32) -> Result<()> {
        Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(Error::from_hresult(OLE_E_ADVISENOTSUPPORTED))
    }
}

#[implement(IDropSource)]
struct CopyDropSource;

impl IDropSource_Impl for CopyDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: windows::Win32::Foundation::BOOL,
        grfkeystate: MODIFIERKEYS_FLAGS,
    ) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & MK_LBUTTON.0) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Start a native OLE copy drag-drop operation for existing file paths in the given order.
/// Runs on a dedicated STA thread so it never blocks the async runtime.
/// Returns `Ok(true)` if dropped, `Ok(false)` if cancelled or no existing paths.
pub fn start_files_drag_copy(raw_paths: &[String]) -> std::result::Result<bool, String> {
    let valid_paths: Vec<PathBuf> = raw_paths
        .iter()
        .map(|s| Path::new(s.trim()).to_path_buf())
        .filter(|p| !p.as_os_str().is_empty() && p.exists())
        .collect();
    if valid_paths.is_empty() {
        return Ok(false);
    }

    let hdrop_bytes = build_hdrop_bytes(&valid_paths);
    let handle = std::thread::Builder::new()
        .name("hanbao-file-drag".into())
        .spawn(move || -> std::result::Result<bool, String> {
            unsafe {
                let hr = OleInitialize(None);
                let uninit = hr.is_ok();
                let data_obj: IDataObject = HdropDataObject { bytes: hdrop_bytes }.into();
                let drop_src: IDropSource = CopyDropSource.into();
                let mut effect = DROPEFFECT::default();
                let res = DoDragDrop(&data_obj, &drop_src, DROPEFFECT_COPY, &mut effect);
                if uninit {
                    OleUninitialize();
                }
                if res == DRAGDROP_S_DROP {
                    Ok(true)
                } else if res == DRAGDROP_S_CANCEL || res == S_FALSE {
                    Ok(false)
                } else {
                    Err(format!("DoDragDrop returned 0x{:08X}", res.0 as u32))
                }
            }
        })
        .map_err(|e| e.to_string())?;

    handle
        .join()
        .map_err(|_| "file drag thread panicked".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdrop_payload_preserves_order_and_double_nul() {
        let paths = vec![PathBuf::from(r"C:\a.txt"), PathBuf::from(r"C:\b.png")];
        let bytes = build_hdrop_bytes(&paths);
        let header_len = std::mem::size_of::<DROPFILES>();
        assert!(bytes.len() > header_len + 4);
        let tail = &bytes[header_len..];
        let u16s: Vec<u16> = tail
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let decoded = String::from_utf16_lossy(&u16s);
        assert_eq!(decoded, "C:\\a.txt\0C:\\b.png\0\0");
    }
}
