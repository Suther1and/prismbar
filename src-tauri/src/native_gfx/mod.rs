//! Shared per-adapter Direct3D11 / DXGI / Direct2D / DirectComposition / DirectWrite spine
//! for PrismBar Native Tools (Window Snap + Screenshots).
//!
//! Architecture contract (Blueprint §1.1–1.4, §1.6, D3):
//! - Zero D3D11/DXGI/D2D devices are created until a tool explicitly calls `device_pool::acquire`.
//! - One refcounted `GfxDevice` per DXGI adapter (`AdapterKey`), multithread-protected
//!   (`ID3D10Multithread::SetMultithreadProtected(TRUE)`), with `D2D1_FACTORY_TYPE_MULTI_THREADED`.
//! - Classic DirectComposition (`IDCompositionDesktopDevice`) and `ID2D1DeviceContext` are
//!   thread-affine and created per tool message-loop thread — completely decoupled from
//!   `backdrop.rs` (WinRT `Windows.UI.Composition` STA).

pub mod device_pool;
pub mod display_map;
pub mod dwrite_fonts;
pub mod overlay_window;
pub mod scene_probe;
pub mod theme_bridge;

use std::fmt;

use windows::core::HRESULT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidateReason {
    DeviceRemoved,
    DisplayChange,
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum GfxError {
    NotInitialized,
    AdapterNotFound,
    DeviceLost(String),
    Win32(String),
    Unsupported(String),
}

impl GfxError {
    pub fn is_device_lost(&self) -> bool {
        matches!(self, Self::DeviceLost(_))
    }

    pub fn from_win32(context: &str, err: windows::core::Error) -> Self {
        let hr = err.code();
        if is_device_lost_hresult(hr) {
            Self::DeviceLost(format!("{context}: {err} (0x{:08X})", hr.0 as u32))
        } else {
            Self::Win32(format!("{context}: {err} (0x{:08X})", hr.0 as u32))
        }
    }

    pub fn from_hresult(context: &str, hr: HRESULT) -> Self {
        if is_device_lost_hresult(hr) {
            Self::DeviceLost(format!("{context}: HRESULT 0x{:08X}", hr.0 as u32))
        } else {
            Self::Win32(format!("{context}: HRESULT 0x{:08X}", hr.0 as u32))
        }
    }
}

impl fmt::Display for GfxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInitialized => write!(f, "native_gfx not initialized"),
            Self::AdapterNotFound => write!(f, "DXGI adapter not found"),
            Self::DeviceLost(msg) => write!(f, "DXGI device lost: {msg}"),
            Self::Win32(msg) => write!(f, "Win32 graphics error: {msg}"),
            Self::Unsupported(msg) => write!(f, "Unsupported graphics operation: {msg}"),
        }
    }
}

impl std::error::Error for GfxError {}

/// Classifies DXGI / D2D / DWM HRESULTs that indicate device loss or target recreation.
pub fn is_device_lost_hresult(hr: HRESULT) -> bool {
    matches!(
        hr.0 as u32,
        0x887A_0005 // DXGI_ERROR_DEVICE_REMOVED
            | 0x887A_0006 // DXGI_ERROR_DEVICE_HUNG
            | 0x887A_0007 // DXGI_ERROR_DEVICE_RESET
            | 0x887A_0020 // DXGI_ERROR_DRIVER_INTERNAL_ERROR
            | 0x887A_0026 // DXGI_ERROR_ACCESS_LOST
            | 0x8899_000C // D2DERR_RECREATE_TARGET
            | 0x8026_3001 // DWM_E_COMPOSITIONDISABLED
    )
}

/// Lightweight initialization (zero D3D11 devices created until a tool acquires a lease).
pub fn init() {}

/// Releases all pooled devices and invalidates active leases on PrismBar exit.
pub fn shutdown() {
    device_pool::invalidate_all(InvalidateReason::Shutdown);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_lost_hresult_classification() {
        assert!(is_device_lost_hresult(HRESULT(0x887A_0005u32 as i32)));
        assert!(is_device_lost_hresult(HRESULT(0x887A_0007u32 as i32)));
        assert!(is_device_lost_hresult(HRESULT(0x8899_000Cu32 as i32)));
        assert!(is_device_lost_hresult(HRESULT(0x887A_0026u32 as i32)));
        assert!(!is_device_lost_hresult(HRESULT(0)));
        assert!(!is_device_lost_hresult(HRESULT(0x8007_0057u32 as i32))); // E_INVALIDARG

        let lost = GfxError::from_hresult("present", HRESULT(0x887A_0005u32 as i32));
        assert!(lost.is_device_lost());
        let non_lost = GfxError::from_hresult("arg", HRESULT(0x8007_0057u32 as i32));
        assert!(!non_lost.is_device_lost());
    }
}
