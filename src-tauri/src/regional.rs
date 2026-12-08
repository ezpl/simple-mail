//! Regional format settings (locale name, week rules, short date and time
//! patterns), so dates, times and the calendar match the rest of the desktop.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Regional {
    /// BCP 47 name of the regional format, for example `nb-NO`. Empty means
    /// the webview's own default.
    pub locale: String,
    /// 0 = Monday .. 6 = Sunday (the Windows `LOCALE_IFIRSTDAYOFWEEK` scale).
    pub first_day: u32,
    /// 0 = the week holding 1 January, 1 = the first full week,
    /// 2 = the first week with at least four days (ISO 8601).
    pub first_week: u32,
    /// Windows short date pattern, for example `dd.MM.yyyy`. Empty when unknown.
    pub short_date: String,
    /// Windows short time pattern, for example `HH:mm`. Empty when unknown.
    pub short_time: String,
}

/// ISO 8601 week rules; formats come from the webview's own default.
#[cfg(not(windows))]
pub fn detect() -> Regional {
    Regional {
        locale: String::new(),
        first_day: 0,
        first_week: 2,
        short_date: String::new(),
        short_time: String::new(),
    }
}

#[cfg(windows)]
pub fn detect() -> Regional {
    const LOCALE_SNAME: u32 = 0x5C;
    const LOCALE_SSHORTDATE: u32 = 0x1F;
    const LOCALE_SSHORTTIME: u32 = 0x79;
    const LOCALE_IFIRSTDAYOFWEEK: u32 = 0x100C;
    const LOCALE_IFIRSTWEEKOFYEAR: u32 = 0x100D;
    const LOCALE_RETURN_NUMBER: u32 = 0x2000_0000;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocaleInfoEx(name: *const u16, lctype: u32, data: *mut u16, cch: i32) -> i32;
    }

    // A null locale name means the user default locale, which carries the
    // user's own changes to the regional format. With LOCALE_RETURN_NUMBER
    // the answer is a DWORD written into the buffer.
    let number = |lctype: u32, max: u32, default: u32| -> u32 {
        let mut value: u32 = 0;
        let written = unsafe {
            GetLocaleInfoEx(
                std::ptr::null(),
                lctype | LOCALE_RETURN_NUMBER,
                &mut value as *mut u32 as *mut u16,
                2,
            )
        };
        if written > 0 && value <= max { value } else { default }
    };
    let text = |lctype: u32| -> String {
        let mut buf = [0u16; 128];
        let written =
            unsafe { GetLocaleInfoEx(std::ptr::null(), lctype, buf.as_mut_ptr(), buf.len() as i32) };
        if written > 1 {
            String::from_utf16_lossy(&buf[..(written - 1) as usize])
        } else {
            String::new()
        }
    };

    Regional {
        locale: text(LOCALE_SNAME),
        first_day: number(LOCALE_IFIRSTDAYOFWEEK, 6, 0),
        first_week: number(LOCALE_IFIRSTWEEKOFYEAR, 2, 2),
        short_date: text(LOCALE_SSHORTDATE),
        short_time: text(LOCALE_SSHORTTIME),
    }
}

/// The signed-in user's display name, for example `Ada Lovelace`. Empty when
/// Windows has none (a local account without a full name).
#[cfg(windows)]
pub fn user_display_name() -> String {
    const NAME_DISPLAY: u32 = 3;

    #[link(name = "secur32")]
    extern "system" {
        fn GetUserNameExW(format: u32, name: *mut u16, size: *mut u32) -> u8;
    }

    let mut buf = [0u16; 256];
    let mut size = buf.len() as u32;
    let ok = unsafe { GetUserNameExW(NAME_DISPLAY, buf.as_mut_ptr(), &mut size) };
    if ok != 0 && (size as usize) <= buf.len() {
        String::from_utf16_lossy(&buf[..size as usize]).trim().to_string()
    } else {
        String::new()
    }
}

#[cfg(not(windows))]
pub fn user_display_name() -> String {
    String::new()
}

/// This computer's name, for example `Office-PC`. Empty when the system reports none.
#[cfg(windows)]
pub fn machine_name() -> String {
    const COMPUTER_NAME_DNS_HOSTNAME: u32 = 1;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetComputerNameExW(format: u32, name: *mut u16, size: *mut u32) -> i32;
    }

    let mut buf = [0u16; 256];
    let mut size = buf.len() as u32;
    let ok = unsafe { GetComputerNameExW(COMPUTER_NAME_DNS_HOSTNAME, buf.as_mut_ptr(), &mut size) };
    if ok != 0 && (size as usize) <= buf.len() {
        String::from_utf16_lossy(&buf[..size as usize]).trim().to_string()
    } else {
        std::env::var("COMPUTERNAME").unwrap_or_default().trim().to_string()
    }
}

#[cfg(not(windows))]
pub fn machine_name() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .unwrap_or_default()
        .trim()
        .to_string()
}
