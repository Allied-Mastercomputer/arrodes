//! Whether the person works in a program with more rights than this one. Windows passes no keys and no clicks of such a program on.

use std::sync::OnceLock;

use windows::core::Owned;
use windows::Win32::Foundation::{E_ACCESSDENIED, HANDLE};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY,
};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// How much a process may do; a higher number may do more. One that does not even let itself be asked has more than this one.
fn rights_of(process: u32) -> Option<u32> {
    // SAFETY: both handles are closed by their owners. The answer goes into a buffer that is passed with its length and is aligned
    // for what Windows writes into it; the number is read while the buffer lives.
    unsafe {
        let process = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
        let mut token = HANDLE::default();
        if let Err(error) = OpenProcessToken(*process, TOKEN_QUERY, &raw mut token) {
            return (error.code() == E_ACCESSDENIED).then_some(u32::MAX);
        }
        let token = Owned::new(token);
        let (mut buffer, mut length) = ([0_u64; 16], 0);
        let room = u32::try_from(size_of_val(&buffer)).ok()?;
        let into = Some(buffer.as_mut_ptr().cast());
        GetTokenInformation(*token, TokenIntegrityLevel, into, room, &raw mut length).ok()?;
        let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
        let last = u32::from(*GetSidSubAuthorityCount(label.Label.Sid)).checked_sub(1)?;
        Some(*GetSidSubAuthority(label.Label.Sid, last))
    }
}

/// Whether the keys and clicks of the program in front do not reach this one.
pub fn front_is_out_of_reach() -> bool {
    static OWN: OnceLock<Option<u32>> = OnceLock::new();
    let mut process = 0;
    // SAFETY: the calls only read, and the pointer lives for the call.
    let own = unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut process));
        GetCurrentProcessId()
    };
    if process == 0 || process == own {
        return false;
    }
    let own = *OWN.get_or_init(|| rights_of(own));
    own.zip(rights_of(process)).is_some_and(|(own, theirs)| theirs > own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_knows_its_own_rights() {
        // SAFETY: a plain call.
        let own = unsafe { GetCurrentProcessId() };
        assert!(rights_of(own).is_some_and(|rights| rights > 0 && rights < u32::MAX));
    }
}
