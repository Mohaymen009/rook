//! Stops other programs of the same user from reading the browser's memory or taking its open files.
//! Programs with administrator rights can still do it.
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::{SetKernelObjectSecurity, DACL_SECURITY_INFORMATION};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess};

/// The owner may see that the program runs, wait for it and end it. Naming the owner here also takes
/// away the owner's built-in right to change this list. Windows itself and administrators keep everything.
const RULES: &str = "D:P(A;;0x101001;;;OW)(A;;GA;;;SY)(A;;GA;;;BA)";
const MAY_CHANGE_RULES: u32 = 0x0004_0000;

pub fn process(handle: HANDLE) -> bool {
    let mut rules = null_mut();
    // SAFETY: the text is zero-terminated, and Windows allocates `rules`, which is freed here.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(crate::wide(RULES).as_ptr(), 1, &mut rules, null_mut()) == 0 {
            return false;
        }
        let ok = SetKernelObjectSecurity(handle, DACL_SECURITY_INFORMATION, rules);
        LocalFree(rules);
        ok != 0
    }
}

pub fn myself() {
    // SAFETY: this handle always refers to the running program and needs no closing.
    process(unsafe { GetCurrentProcess() });
}

/// Does the same for the browser's helper programs, and says how many there are.
pub fn children(parent: u32) -> usize {
    let mut count = 0;
    // SAFETY: `entry` has its size set as Windows requires, and both handles are closed.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return 0;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry);
        while more != 0 {
            if entry.th32ParentProcessID == parent {
                count += 1;
                // Refused once it has been done.
                let child = OpenProcess(MAY_CHANGE_RULES, 0, entry.th32ProcessID);
                if !child.is_null() {
                    process(child);
                    CloseHandle(child);
                }
            }
            more = Process32NextW(list, &mut entry);
        }
        CloseHandle(list);
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Threading::{PROCESS_DUP_HANDLE, PROCESS_TERMINATE, PROCESS_VM_READ};

    #[test]
    fn memory_is_closed_to_the_same_user() {
        let mut child = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let may = |right| unsafe {
            let h = OpenProcess(right, 0, child.id());
            if !h.is_null() {
                CloseHandle(h);
            }
            !h.is_null()
        };
        assert!(may(PROCESS_VM_READ));
        assert!(process(child.as_raw_handle() as HANDLE));
        assert!(may(PROCESS_TERMINATE));
        for right in [PROCESS_VM_READ, PROCESS_DUP_HANDLE, MAY_CHANGE_RULES] {
            assert!(!may(right), "{right:x}");
        }
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
