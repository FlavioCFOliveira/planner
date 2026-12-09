//! Windows protected DACL on the configuration directory and file (C6, C10).
//!
//! The only module of the workspace allowed `#[allow(unsafe_code)]` (raw `windows-sys` calls).
//!
//! docs/technical-spec/cli.md#configuration-and-credentials, Protection: the CLI sets on the
//! directory and the file a protected DACL (inheritance off) whose only entry grants the
//! current user access (`SetEntriesInAclW`, `SetNamedSecurityInfoW` with `SE_FILE_OBJECT`),
//! and refuses to read a token from a file whose DACL grants access to anyone else
//! (`GetNamedSecurityInfoW`). Every refusal: exit 8, `CONFIG_PERMISSIONS`.
//!
//! Every handle (`CloseHandle`) and every system allocation (`LocalFree`) is released by a
//! guard, so on every path.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, GetLastError, HANDLE, HLOCAL, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    EXPLICIT_ACCESS_W, GetNamedSecurityInfoW, NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, SET_ACCESS,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACE_FLAGS, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
    DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetAclInformation, GetTokenInformation,
    NO_INHERITANCE, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID,
    SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
use windows_sys::Win32::System::SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::output::{CliError, ErrorCode};

/// Sets the owner-only protected DACL on the configuration directory. Its single entry is
/// inherited by files and subdirectories, so a file created inside (the temporary file of an
/// atomic write) is owner-only from its creation.
pub fn protect_dir(path: &Path) -> Result<(), CliError> {
    set_owner_only(path, SUB_CONTAINERS_AND_OBJECTS_INHERIT)
}

/// Sets the owner-only protected DACL on the configuration file.
pub fn protect_file(path: &Path) -> Result<(), CliError> {
    set_owner_only(path, NO_INHERITANCE)
}

/// Refuses `path` unless every entry of its DACL is for the current user's SID.
///
/// A NULL DACL grants everyone full access and is refused; so is any entry type other than
/// access-allowed and access-denied, whose layout (a SID after the mask) is the only one
/// checked.
pub fn verify_owner_only(path: &Path) -> Result<(), CliError> {
    let user = UserSid::current()?;
    let wide = wide_path(path);
    let mut dacl: *mut ACL = ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string alive for the call; the out-pointers
    // point to live locals; the owner, group and SACL out-pointers are NULL, which the API
    // accepts when the matching information is not requested.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            &raw mut dacl,
            ptr::null_mut(),
            &raw mut descriptor,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(win_error(
            path,
            "cannot read the access control list of",
            rc,
        ));
    }
    // `dacl` points into `descriptor`, freed by this guard after the last use of `dacl`.
    let _descriptor = LocalGuard(descriptor);
    if dacl.is_null() {
        return Err(refused(
            path,
            "has no access control list, which grants everyone access",
        ));
    }
    let mut info = ACL_SIZE_INFORMATION::default();
    // SAFETY: `dacl` is a valid ACL owned by `descriptor`, alive until `_descriptor` drops;
    // `info` is a live, correctly sized ACL_SIZE_INFORMATION.
    let ok = unsafe {
        GetAclInformation(
            dacl,
            (&raw mut info).cast::<c_void>(),
            u32::try_from(size_of::<ACL_SIZE_INFORMATION>()).unwrap_or(u32::MAX),
            AclSizeInformation,
        )
    };
    if ok == 0 {
        return Err(last_error(path, "cannot read the access control list of"));
    }
    for index in 0..info.AceCount {
        let mut ace: *mut c_void = ptr::null_mut();
        // SAFETY: `dacl` is valid (above) and `index` is below its ACE count.
        if unsafe { GetAce(dacl, index, &raw mut ace) } == 0 {
            return Err(last_error(path, "cannot read the access control list of"));
        }
        // SAFETY: GetAce succeeded, so `ace` points to an ACE inside `dacl`, which starts with
        // an ACE_HEADER and is at least DWORD-aligned.
        let ace_type = u32::from(unsafe { (*ace.cast::<ACE_HEADER>()).AceType });
        if ace_type != ACCESS_ALLOWED_ACE_TYPE && ace_type != ACCESS_DENIED_ACE_TYPE {
            return Err(refused(
                path,
                "has an access control entry of an unexpected type",
            ));
        }
        // ACCESS_ALLOWED_ACE and ACCESS_DENIED_ACE share one layout: header, mask, then the
        // SID starting at `SidStart`.
        // SAFETY: the type check above guarantees that layout; `&raw const` takes the field's
        // address without creating a reference to the variable-length SID.
        let sid: PSID = unsafe { (&raw const (*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart) }
            .cast_mut()
            .cast::<c_void>();
        // SAFETY: both SIDs are valid: `sid` lives in `dacl`, the user's SID in `user`.
        if unsafe { EqualSid(sid, user.psid()) } == 0 {
            return Err(refused(path, "grants access to another account"));
        }
    }
    Ok(())
}

/// Sets on `path` a protected DACL (inheritance from the parent off) with one entry granting
/// the current user full access, with `inheritance` flags.
fn set_owner_only(path: &Path, inheritance: ACE_FLAGS) -> Result<(), CliError> {
    let user = UserSid::current()?;
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: FILE_ALL_ACCESS,
        grfAccessMode: SET_ACCESS,
        grfInheritance: inheritance,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_USER,
            // With TRUSTEE_IS_SID the name member carries the SID pointer.
            ptstrName: user.psid().cast::<u16>(),
        },
    };
    let mut acl: *mut ACL = ptr::null_mut();
    // SAFETY: `entry` is one valid EXPLICIT_ACCESS_W whose SID is alive in `user`; no old ACL
    // is merged (NULL); `acl` receives a LocalAlloc'd ACL, freed by the guard below.
    let rc = unsafe { SetEntriesInAclW(1, &raw const entry, ptr::null(), &raw mut acl) };
    if rc != ERROR_SUCCESS {
        return Err(win_error(
            path,
            "cannot build the access control list of",
            rc,
        ));
    }
    let _acl = LocalGuard(acl.cast::<c_void>());
    let wide = wide_path(path);
    // SAFETY: `wide` is NUL-terminated and alive; `acl` is the valid ACL built above; owner,
    // group and SACL are NULL because only the DACL is set.
    let rc = unsafe {
        SetNamedSecurityInfoW(
            wide.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            ptr::null_mut(),
            acl,
            ptr::null(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(win_error(path, "cannot set the access control list of", rc));
    }
    Ok(())
}

/// The current user's SID, read from the process token as a `TOKEN_USER` structure whose SID
/// points inside the same buffer.
struct UserSid {
    /// `u64` elements keep the buffer aligned for `TOKEN_USER` (pointer alignment).
    buf: Vec<u64>,
}

impl UserSid {
    fn current() -> Result<Self, CliError> {
        let mut token: HANDLE = ptr::null_mut();
        // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing; `token`
        // is a live out-pointer.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
            return Err(user_error("cannot open the process token"));
        }
        let token = HandleGuard(token);
        let mut len: u32 = 0;
        // SAFETY: a NULL buffer of length 0 asks for the required length in `len`.
        let ok =
            unsafe { GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &raw mut len) };
        // SAFETY: GetLastError has no preconditions.
        if ok != 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || len == 0 {
            return Err(user_error(
                "cannot read the current user from the process token",
            ));
        }
        let mut buf = vec![0_u64; (len as usize).div_ceil(size_of::<u64>())];
        // SAFETY: `buf` holds at least `len` bytes, aligned for TOKEN_USER.
        let ok = unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                buf.as_mut_ptr().cast::<c_void>(),
                len,
                &raw mut len,
            )
        };
        if ok == 0 {
            return Err(user_error(
                "cannot read the current user from the process token",
            ));
        }
        Ok(Self { buf })
    }

    /// The SID; valid while `self` lives.
    fn psid(&self) -> PSID {
        // SAFETY: `buf` was filled by GetTokenInformation(TokenUser), so it starts with a
        // TOKEN_USER and is aligned for it (u64 elements).
        unsafe { (*self.buf.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

/// Closes a kernel handle on drop.
struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the handle came from OpenProcessToken and is closed exactly once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Frees a `LocalAlloc` allocation returned by the security API on drop.
struct LocalGuard(HLOCAL);

impl Drop for LocalGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer was allocated by the system with LocalAlloc (security
            // descriptor or ACL) and is freed exactly once.
            unsafe { LocalFree(self.0) };
        }
    }
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn refused(path: &Path, reason: &str) -> CliError {
    CliError::new(
        ErrorCode::ConfigPermissions,
        format!(
            "{} {reason}; only the current user may access it",
            path.display()
        ),
    )
}

fn win_error(path: &Path, action: &str, code: u32) -> CliError {
    CliError::new(
        ErrorCode::ConfigPermissions,
        format!("{action} {} (Windows error {code})", path.display()),
    )
}

fn last_error(path: &Path, action: &str) -> CliError {
    // SAFETY: GetLastError has no preconditions.
    win_error(path, action, unsafe { GetLastError() })
}

fn user_error(action: &str) -> CliError {
    // SAFETY: GetLastError has no preconditions.
    let code = unsafe { GetLastError() };
    CliError::new(
        ErrorCode::ConfigPermissions,
        format!("{action} (Windows error {code})"),
    )
}
