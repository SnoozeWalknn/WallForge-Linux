//! RAII wrappers for Win32 handles so OS resources cannot leak.

use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::io::AsRawHandle;
use std::process::Child;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HINSTANCE, HWND};
use windows::Win32::Graphics::Gdi::{DeleteObject, HBRUSH, HDC, HGDIOBJ, ReleaseDC};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Power::{HPOWERNOTIFY, UnregisterPowerSettingNotification};
use windows::Win32::System::RemoteDesktop::WTSUnRegisterSessionNotification;
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, IsWindow, UnregisterClassW};
use windows::core::PCWSTR;

use crate::error::{Result, win32_err};

/// Owns a Win32 `HWND` and destroys it via `DestroyWindow` on drop.
#[derive(Debug)]
pub struct OwnedHwnd(HWND);

impl OwnedHwnd {
    /// Takes ownership of a newly created `HWND`.
    ///
    /// # Safety
    /// Caller must ensure `hwnd` is a valid window owned by the current thread
    /// and is not already managed by another `OwnedHwnd`.
    #[must_use]
    pub const unsafe fn from_raw(hwnd: HWND) -> Self {
        Self(hwnd)
    }

    /// Returns the underlying raw `HWND`.
    #[must_use]
    pub const fn raw(&self) -> HWND {
        self.0
    }

    /// Returns the raw handle as an `isize` suitable for `raw-window-handle` or FFI.
    #[must_use]
    pub fn as_isize(&self) -> isize {
        self.0.0 as isize
    }
}

impl Drop for OwnedHwnd {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: `self.0` was validly owned by this `OwnedHwnd`. Checking `IsWindow`
            // prevents double-destroy if Explorer destroyed a child window externally
            // (for example, during an `explorer.exe` restart).
            unsafe {
                if IsWindow(Some(self.0)).as_bool() {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
    }
}

/// Owns a registered Win32 window class atom/name and unregisters it on drop.
#[derive(Debug)]
pub struct WindowClassGuard {
    class_name_wide: Vec<u16>,
    hinstance: HINSTANCE,
}

impl WindowClassGuard {
    /// Creates a guard for a successfully registered window class.
    ///
    /// # Safety
    /// Caller must ensure `class_name_wide` is NUL-terminated and was registered
    /// against `hinstance`.
    #[must_use]
    pub const unsafe fn new(class_name_wide: Vec<u16>, hinstance: HINSTANCE) -> Self {
        Self {
            class_name_wide,
            hinstance,
        }
    }

    /// Returns the NUL-terminated UTF-16 class name pointer.
    #[must_use]
    pub fn as_pcwstr(&self) -> PCWSTR {
        PCWSTR::from_raw(self.class_name_wide.as_ptr())
    }
}

impl Drop for WindowClassGuard {
    fn drop(&mut self) {
        // SAFETY: `class_name_wide` is NUL-terminated and outlives the `UnregisterClassW` call.
        // Ignoring error is safe if windows of this class are still tearing down.
        unsafe {
            let _ = UnregisterClassW(self.as_pcwstr(), Some(self.hinstance));
        }
    }
}

/// Owns a borrowed window `HDC` acquired via `GetDC` and releases it on drop.
#[derive(Debug)]
pub struct OwnedWindowDc {
    hwnd: HWND,
    hdc: HDC,
}

impl OwnedWindowDc {
    /// Takes ownership of an `HDC` obtained via `GetDC(Some(hwnd))`.
    ///
    /// # Safety
    /// `hdc` must have been acquired with `GetDC` for `hwnd` and not yet released.
    #[must_use]
    pub const unsafe fn from_raw(hwnd: HWND, hdc: HDC) -> Self {
        Self { hwnd, hdc }
    }

    /// Returns the raw `HDC`.
    #[must_use]
    pub const fn raw(&self) -> HDC {
        self.hdc
    }
}

impl Drop for OwnedWindowDc {
    fn drop(&mut self) {
        if !self.hdc.0.is_null() {
            // SAFETY: `self.hdc` was acquired from `GetDC` for `self.hwnd` and has not been released.
            unsafe {
                let _ = ReleaseDC(Some(self.hwnd), self.hdc);
            }
        }
    }
}

/// Owns a GDI `HBRUSH` and deletes it with `DeleteObject` on drop.
#[derive(Debug)]
pub struct OwnedBrush(HBRUSH);

impl OwnedBrush {
    /// Takes ownership of a newly created `HBRUSH`.
    ///
    /// # Safety
    /// `brush` must be a valid GDI brush handle created by the caller (not a stock object).
    #[must_use]
    pub const unsafe fn from_raw(brush: HBRUSH) -> Self {
        Self(brush)
    }

    /// Returns the raw `HBRUSH`.
    #[must_use]
    pub const fn raw(&self) -> HBRUSH {
        self.0
    }
}

impl Drop for OwnedBrush {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: `self.0` is an owned GDI brush created by the caller and not selected into any DC.
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

/// Unregisters a WTS session notification registration on drop.
#[derive(Debug)]
pub struct WtsSessionNotifyGuard(HWND);

impl WtsSessionNotifyGuard {
    /// Creates a guard for a registered WTS session notification window.
    ///
    /// # Safety
    /// `hwnd` must have been successfully registered via `WTSRegisterSessionNotification`.
    #[must_use]
    pub const unsafe fn from_raw(hwnd: HWND) -> Self {
        Self(hwnd)
    }
}

impl Drop for WtsSessionNotifyGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: `self.0` was registered with `WTSRegisterSessionNotification`.
            unsafe {
                if IsWindow(Some(self.0)).as_bool() {
                    let _ = WTSUnRegisterSessionNotification(self.0);
                }
            }
        }
    }
}

/// Unregisters a Windows power setting notification handle on drop.
#[derive(Debug)]
pub struct PowerNotifyGuard(HPOWERNOTIFY);

impl PowerNotifyGuard {
    /// Takes ownership of a power notification handle returned by `RegisterPowerSettingNotification`.
    ///
    /// # Safety
    /// `handle` must be a valid handle returned by `RegisterPowerSettingNotification`.
    #[must_use]
    pub const unsafe fn from_raw(handle: HPOWERNOTIFY) -> Self {
        Self(handle)
    }
}

impl Drop for PowerNotifyGuard {
    fn drop(&mut self) {
        if self.0.0 != 0 {
            // SAFETY: `self.0` is a valid power notification registration handle.
            unsafe {
                let _ = UnregisterPowerSettingNotification(self.0);
            }
        }
    }
}

/// Encodes a Rust string slice as a NUL-terminated UTF-16 vector for Win32 `*W` APIs.
#[must_use]
pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Public RAII Win32 Job Object that terminates all assigned child processes when dropped.
pub struct KillOnCloseJob(HANDLE);

impl KillOnCloseJob {
    /// Creates an anonymous Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    pub fn create() -> Result<Self> {
        // SAFETY: Creating an anonymous Job Object requires no external pointers; the returned
        // handle is owned by `KillOnCloseJob` and closed on drop.
        let handle = unsafe { CreateJobObjectW(None, PCWSTR::null()) }
            .map_err(|e| win32_err("CreateJobObjectW", e))?;

        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        // SAFETY: `info` is a valid, stack-allocated `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`
        // matching `JobObjectExtendedLimitInformation` and its exact byte size.
        let res = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if let Err(err) = res {
            // SAFETY: `handle` is valid and not yet wrapped in `Self`.
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(win32_err("SetInformationJobObject", err));
        }
        Ok(Self(handle))
    }

    /// Assigns a live child process to this Job Object.
    pub fn assign_child(&self, child: &Child) -> Result<()> {
        let proc_handle = HANDLE(child.as_raw_handle());
        // SAFETY: Both `self.0` (Job Object) and `proc_handle` (live `std::process::Child`)
        // are valid Win32 handles for the duration of this call.
        unsafe { AssignProcessToJobObject(self.0, proc_handle) }
            .map_err(|e| win32_err("AssignProcessToJobObject", e))
    }
}

impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` is owned exclusively by this guard; closing it triggers
            // `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` for any remaining child processes.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}
