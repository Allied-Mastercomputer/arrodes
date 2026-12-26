//! What keeps the app standing at the edge to Windows, and what tells why it fell when it did.

use windows::core::PCWSTR;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::Com::CoIncrementMTAUsage;
use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};

/// Lets whatever comes next see the fault too, so Windows writes its own report.
const GO_ON: i32 = 0;

/// Call it once, before anything else of Windows is used.
pub fn stand_firm() {
    // SAFETY: the filter is a plain function that lives as long as the program. The other call has no requirements.
    unsafe {
        SetUnhandledExceptionFilter(Some(tell));
        // recording, videos and the webcam share this. Without a hold of our own Windows takes it down with the last thread
        // that asked for it, also while a file is still being written
        let _ = CoIncrementMTAUsage();
    }
}

/// A fault outside of Rust, such as in a driver or a codec, ends the program without a word of its own.
unsafe extern "system" fn tell(fault: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows passes the record of the fault, which lives during this call.
    if let Some(record) = unsafe { fault.as_ref().and_then(|fault| fault.ExceptionRecord.as_ref()) } {
        let (place, offset) = library_at(record.ExceptionAddress as usize);
        let code = record.ExceptionCode.0.cast_unsigned();
        arrodes_core::log::note(format_args!("crash: {code:#010x} in {place} at {offset:#x}"));
    }
    GO_ON
}

/// The file a place in memory belongs to, without its folder, and how far into it the place lies.
fn library_at(address: usize) -> (String, usize) {
    let (mut library, mut path) = (HMODULE::default(), [0_u16; 512]);
    let how = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: with these flags the second argument is an address and not a name, and nothing has to be given back. The path
    // goes into a buffer passed with its length.
    let length = unsafe {
        if GetModuleHandleExW(how, PCWSTR(address as *const u16), &raw mut library).is_err() {
            return ("no library".to_owned(), address);
        }
        GetModuleFileNameW(Some(library), &mut path)
    };
    let path = String::from_utf16_lossy(&path[..(length as usize).min(path.len())]);
    let name = path.rsplit('\\').next().unwrap_or_default().to_owned();
    (name, address.wrapping_sub(library.0 as usize))
}
