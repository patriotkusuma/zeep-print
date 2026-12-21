//! Windows RAW Print Spooler (`winspool.drv`) discovery and byte writer.
//! Uses minimal direct Win32 FFI so zero external Windows SDK crates are required.

use crate::{slugify, DetectedPrinter, TransportKind};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

const PRINTER_ENUM_LOCAL: u32 = 0x0000_0002;
const PRINTER_ENUM_CONNECTIONS: u32 = 0x0000_0004;

#[repr(C)]
struct PrinterInfo4W {
    p_printer_name: *mut u16,
    p_server_name: *mut u16,
    attributes: u32,
}

#[repr(C)]
struct DocInfo1W {
    p_doc_name: *mut u16,
    p_output_file: *mut u16,
    p_datatype: *mut u16,
}

#[link(name = "winspool")]
extern "system" {
    fn EnumPrintersW(
        flags: u32,
        name: *mut u16,
        level: u32,
        p_printer_enum: *mut u8,
        cb_buf: u32,
        pcb_needed: *mut u32,
        pc_returned: *mut u32,
    ) -> i32;

    fn OpenPrinterW(
        p_printer_name: *const u16,
        ph_printer: *mut *mut std::ffi::c_void,
        p_default: *const std::ffi::c_void,
    ) -> i32;

    fn ClosePrinter(h_printer: *mut std::ffi::c_void) -> i32;

    fn StartDocPrinterW(
        h_printer: *mut std::ffi::c_void,
        level: u32,
        p_doc_info: *const DocInfo1W,
    ) -> u32;

    fn EndDocPrinter(h_printer: *mut std::ffi::c_void) -> i32;

    fn StartPagePrinter(h_printer: *mut std::ffi::c_void) -> i32;

    fn EndPagePrinter(h_printer: *mut std::ffi::c_void) -> i32;

    fn WritePrinter(
        h_printer: *mut std::ffi::c_void,
        p_buf: *const u8,
        cb_buf: u32,
        pc_written: *mut u32,
    ) -> i32;
}

pub fn discover_windows() -> Vec<DetectedPrinter> {
    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let mut needed: u32 = 0;
    let mut returned: u32 = 0;

    unsafe {
        let _ = EnumPrintersW(flags, ptr::null_mut(), 4, ptr::null_mut(), 0, &mut needed, &mut returned);
        if needed == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = EnumPrintersW(
            flags,
            ptr::null_mut(),
            4,
            buf.as_mut_ptr(),
            needed,
            &mut needed,
            &mut returned,
        );
        if ok == 0 {
            return Vec::new();
        }

        let entries = buf.as_ptr() as *const PrinterInfo4W;
        let mut out = Vec::with_capacity(returned as usize);
        for i in 0..(returned as usize) {
            let info = &*entries.add(i);
            let name = wide_ptr_to_string(info.p_printer_name);
            if name.is_empty() {
                continue;
            }
            out.push(DetectedPrinter {
                id: format!("win-{}", slugify(&name)),
                name: name.clone(),
                target: format!("spool://{name}"),
                kind: TransportKind::WindowsSpooler,
                usb_vid: None,
                usb_pid: None,
                matched_profile_id: None,
                paper_width_mm: 58,
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }
}

pub fn write_raw_spooler(printer_name: &str, data: &[u8]) -> Result<usize, String> {
    let wide_name = to_wide_null(printer_name);
    let mut doc_name = to_wide_null("zeep RAW Print Job");
    let mut datatype = to_wide_null("RAW");

    unsafe {
        let mut handle: *mut std::ffi::c_void = ptr::null_mut();
        if OpenPrinterW(wide_name.as_ptr(), &mut handle, ptr::null()) == 0 || handle.is_null() {
            return Err(format!("OpenPrinterW failed for '{printer_name}'."));
        }

        let doc = DocInfo1W {
            p_doc_name: doc_name.as_mut_ptr(),
            p_output_file: ptr::null_mut(),
            p_datatype: datatype.as_mut_ptr(),
        };

        let job_id = StartDocPrinterW(handle, 1, &doc);
        if job_id == 0 {
            ClosePrinter(handle);
            return Err(format!("StartDocPrinterW failed for '{printer_name}'."));
        }

        if StartPagePrinter(handle) == 0 {
            EndDocPrinter(handle);
            ClosePrinter(handle);
            return Err(format!("StartPagePrinter failed for '{printer_name}'."));
        }

        let mut written: u32 = 0;
        let ok = WritePrinter(handle, data.as_ptr(), data.len() as u32, &mut written);
        EndPagePrinter(handle);
        EndDocPrinter(handle);
        ClosePrinter(handle);

        if ok == 0 {
            return Err(format!("WritePrinter failed for '{printer_name}'."));
        }
        Ok(written as usize)
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

unsafe fn wide_ptr_to_string(ptr: *mut u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    String::from_utf16_lossy(slice)
}
