#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    if let Some(result) = installer_bootstrap::handle_command() {
        match result {
            Ok(()) => return,
            Err(()) => std::process::exit(1),
        }
    }
    clasht_lib::run();
}

#[cfg(windows)]
mod installer_bootstrap {
    use std::{
        ffi::c_void,
        fs::OpenOptions,
        io::Write,
        mem::size_of,
        path::{Path, PathBuf},
    };

    use windows_sys::Win32::{
        Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_INSUFFICIENT_BUFFER, HANDLE},
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TokenElevation, TokenUser,
            TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    const CURRENT_USER_SID: &str = "--installer-current-user-sid";
    const TOKEN_IS_ELEVATED: &str = "--installer-token-is-elevated";

    struct Token(HANDLE);

    impl Drop for Token {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub(super) fn handle_command() -> Option<Result<(), ()>> {
        let mut arguments = std::env::args_os().skip(1);
        let command = arguments.next()?;
        let output_path = arguments.next().map(PathBuf::from);
        if arguments.next().is_some() {
            return Some(Err(()));
        }
        match command.to_str() {
            Some(CURRENT_USER_SID) => Some(
                current_user_sid().and_then(|value| emit_value(&value, output_path.as_deref())),
            ),
            Some(TOKEN_IS_ELEVATED) => Some(token_is_elevated().and_then(|value| {
                emit_value(if value { "1" } else { "0" }, output_path.as_deref())
            })),
            _ => None,
        }
    }

    fn emit_value(value: &str, output_path: Option<&Path>) -> Result<(), ()> {
        if let Some(path) = output_path {
            let mut output = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|_| ())?;
            output.write_all(value.as_bytes()).map_err(|_| ())
        } else {
            println!("{value}");
            Ok(())
        }
    }

    fn current_token() -> Result<Token, ()> {
        let mut token: HANDLE = std::ptr::null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0
            || token.is_null()
        {
            Err(())
        } else {
            Ok(Token(token))
        }
    }

    fn current_user_sid() -> Result<String, ()> {
        let token = current_token()?;
        let mut required = 0;
        unsafe { GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut required) };
        if required < size_of::<TOKEN_USER>() as u32
            || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER
        {
            return Err(());
        }
        let mut buffer = vec![0_u8; required as usize];
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                buffer.as_mut_ptr().cast::<c_void>(),
                required,
                &mut required,
            )
        } == 0
        {
            return Err(());
        }
        let token_user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
        let mut sid_string: *mut u16 = std::ptr::null_mut();
        if token_user.User.Sid.is_null()
            || unsafe { ConvertSidToStringSidW(token_user.User.Sid, &mut sid_string) } == 0
            || sid_string.is_null()
        {
            return Err(());
        }
        let mut length = 0;
        while unsafe { *sid_string.add(length) } != 0 {
            length += 1;
        }
        let value =
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(sid_string, length) });
        unsafe { LocalFree(sid_string.cast()) };
        if value.starts_with("S-1-") && value.len() <= 184 {
            Ok(value)
        } else {
            Err(())
        }
    }

    fn token_is_elevated() -> Result<bool, ()> {
        let token = current_token()?;
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned = 0;
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenElevation,
                (&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>(),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            )
        } == 0
            || returned != size_of::<TOKEN_ELEVATION>() as u32
        {
            Err(())
        } else {
            Ok(elevation.TokenIsElevated != 0)
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn bootstrap_reads_a_bounded_current_user_sid_and_elevation_state() {
            let sid = super::current_user_sid().unwrap();
            assert!(sid.starts_with("S-1-"));
            assert!(sid.len() <= 184);
            super::token_is_elevated().unwrap();
        }
    }
}
