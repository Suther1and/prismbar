//! Per-adapter D3D11 / DXGI / D2D1 / DWrite device pool with refcounted leases,
//! idle trim, and device-lost invalidation (Blueprint §1.2, D3).
//!
//! Invariants:
//! - Zero D3D11/DXGI/D2D devices are created until `acquire()` is explicitly called.
//! - D3D11 devices use `D3D11_CREATE_DEVICE_BGRA_SUPPORT`, feature level 11_0+, NO `SINGLETHREADED`,
//!   and enable `ID3D10Multithread::SetMultithreadProtected(TRUE)`.
//! - D2D factory uses `D2D1_FACTORY_TYPE_MULTI_THREADED`.
//! - When the last `GfxLease` for an adapter drops, the pool calls `IDXGIDevice3::Trim()` and
//!   evicts the entry so the `GfxDevice` frees cleanly with zero leaks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use windows::core::{Interface, HRESULT};
use windows::Win32::Foundation::{HMODULE, LUID, POINT};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_MULTI_THREADED,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D10::ID3D10Multithread;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory5, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIDevice3, IDXGIFactory1,
    IDXGIFactory2, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_NOT_FOUND,
};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};

use super::display_map::Rotation;
use super::{GfxError, InvalidateReason};
use crate::coordinator::PixelRect;

/// Packed DXGI adapter LUID (`LowPart | (HighPart << 32)`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdapterKey(pub i64);

impl AdapterKey {
    pub const fn from_luid(luid: LUID) -> Self {
        Self(((luid.HighPart as i64) << 32) | ((luid.LowPart as u32) as i64))
    }

    pub const fn to_luid(self) -> LUID {
        LUID {
            LowPart: self.0 as u32,
            HighPart: (self.0 >> 32) as i32,
        }
    }

    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GfxOwner {
    WindowSnap,
    Screenshots,
}

#[derive(Debug, Clone)]
pub struct OutputDescriptor {
    pub adapter: AdapterKey,
    pub output_index: u32,
    pub hmonitor: isize,
    pub desktop_rect: PixelRect,
    pub device_name: String,
    pub rotation: Rotation,
    pub attached_to_desktop: bool,
}

#[derive(Debug, Clone)]
pub struct AdapterOutputs {
    pub adapter: AdapterKey,
    pub adapter_index: u32,
    pub description: String,
    pub outputs: Vec<OutputDescriptor>,
}

pub struct GfxDevice {
    pub luid: AdapterKey,
    pub d3d: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub dxgi: IDXGIDevice,
    pub d2d_factory: ID2D1Factory1,
    pub d2d: ID2D1Device,
    pub dwrite: IDWriteFactory5,
}

impl GfxDevice {
    /// Creates a thread-affine `ID2D1DeviceContext` on the caller's tool thread.
    pub fn create_d2d_context(&self) -> Result<ID2D1DeviceContext, GfxError> {
        unsafe {
            self.d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| GfxError::from_win32("ID2D1Device::CreateDeviceContext", e))
        }
    }

    /// Creates a thread-affine classic `IDCompositionDesktopDevice` backed by this device's
    /// `ID2D1Device` (supporting both swapchain visuals and Direct2D-drawn DComp surfaces).
    pub fn create_dcomp_device(&self) -> Result<IDCompositionDesktopDevice, GfxError> {
        unsafe {
            DCompositionCreateDevice2(&self.d2d)
                .map_err(|e| GfxError::from_win32("DCompositionCreateDevice2", e))
        }
    }

    /// Returns the `IDXGIAdapter1` that owns this device.
    pub fn dxgi_adapter(&self) -> Result<IDXGIAdapter1, GfxError> {
        unsafe {
            let adapter = self
                .dxgi
                .GetAdapter()
                .map_err(|e| GfxError::from_win32("IDXGIDevice::GetAdapter", e))?;
            adapter
                .cast::<IDXGIAdapter1>()
                .map_err(|e| GfxError::from_win32("IDXGIAdapter::cast<IDXGIAdapter1>", e))
        }
    }

    /// Returns the parent `IDXGIFactory2` for swapchain creation (`CreateSwapChainForComposition`).
    pub fn dxgi_factory(&self) -> Result<IDXGIFactory2, GfxError> {
        unsafe {
            let adapter = self
                .dxgi
                .GetAdapter()
                .map_err(|e| GfxError::from_win32("IDXGIDevice::GetAdapter", e))?;
            adapter
                .GetParent::<IDXGIFactory2>()
                .map_err(|e| GfxError::from_win32("IDXGIAdapter::GetParent<IDXGIFactory2>", e))
        }
    }

    /// Returns `S_OK` while the device is healthy, or a `DXGI_ERROR_DEVICE_*` HRESULT if lost.
    pub fn device_removed_reason(&self) -> HRESULT {
        unsafe { self.d3d.GetDeviceRemovedReason().into() }
    }

    pub fn is_alive(&self) -> bool {
        self.device_removed_reason().is_ok()
    }

    pub fn trim(&self) {
        trim_device(self);
    }
}

/// Refcounted lease keeping an adapter's `GfxDevice` alive in the pool.
pub struct GfxLease {
    pub luid: AdapterKey,
    pub owner: GfxOwner,
    generation: u64,
    released: bool,
}

impl GfxLease {
    /// Returns `true` if this lease is still active AND belongs to the pool's current generation
    /// for its adapter (`H5`: detects stale devices after `invalidate_all`).
    pub fn is_current(&self) -> bool {
        if self.released {
            return false;
        }
        let guard = pool_cell().lock().unwrap_or_else(|e| e.into_inner());
        guard
            .entries
            .get(&self.luid)
            .is_some_and(|e| e.generation == self.generation)
    }

    /// Explicitly releases this lease early (equivalent to dropping it).
    pub fn release(mut self) {
        self.release_inner();
    }

    fn release_inner(&mut self) {
        if self.released {
            return;
        }
        self.released = true;
        release_lease(self.luid, self.owner, self.generation);
    }
}

impl Drop for GfxLease {
    fn drop(&mut self) {
        self.release_inner();
    }
}

struct PoolEntry {
    generation: u64,
    device: Arc<GfxDevice>,
    active_leases: usize,
    owners: HashMap<GfxOwner, usize>,
}

#[derive(Default)]
struct DevicePoolState {
    generation: u64,
    entries: HashMap<AdapterKey, PoolEntry>,
    last_invalidate: Option<InvalidateReason>,
}

static POOL: OnceLock<Mutex<DevicePoolState>> = OnceLock::new();

fn pool_cell() -> &'static Mutex<DevicePoolState> {
    POOL.get_or_init(|| Mutex::new(DevicePoolState::default()))
}

fn release_lease(luid: AdapterKey, owner: GfxOwner, generation: u64) {
    let evicted: Option<Arc<GfxDevice>> = {
        let mut guard = pool_cell().lock().unwrap_or_else(|e| e.into_inner());
        let mut should_remove = false;
        if let Some(entry) = guard.entries.get_mut(&luid) {
            if entry.generation == generation {
                entry.active_leases = entry.active_leases.saturating_sub(1);
                if let Some(cnt) = entry.owners.get_mut(&owner) {
                    *cnt = cnt.saturating_sub(1);
                    if *cnt == 0 {
                        entry.owners.remove(&owner);
                    }
                }
                if entry.active_leases == 0 {
                    should_remove = true;
                }
            }
        }
        if should_remove {
            guard.entries.remove(&luid).map(|e| e.device)
        } else {
            None
        }
    };

    if let Some(dev) = evicted {
        // MEDIUM-1: Call ClearState() ONLY on sole/final release (refcount == 0 and no concurrent
        // `Arc<GfxDevice>` holder remains) so we never unbind render targets out from under
        // another tool thread sharing the same immediate context.
        if Arc::strong_count(&dev) == 1 {
            unsafe {
                dev.ctx.ClearState();
            }
        }
        trim_device(&dev);
    }
}

/// Resolves `None` to the DXGI adapter owning the primary monitor (or the first active adapter).
pub fn resolve_primary_adapter() -> Option<AdapterKey> {
    let primary_hmon =
        unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY).0 as isize };
    let adapters = adapters_with_outputs();
    if primary_hmon != 0 {
        for a in &adapters {
            if a.outputs.iter().any(|o| o.hmonitor == primary_hmon) {
                return Some(a.adapter);
            }
        }
    }
    if let Some(first) = adapters.first() {
        return Some(first.adapter);
    }
    // Fallback for headless/RDP sessions where DXGI reports 0 attached outputs: pick adapter 0.
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let adapter = factory.EnumAdapters1(0).ok()?;
        let desc = adapter.GetDesc1().ok()?;
        Some(AdapterKey::from_luid(desc.AdapterLuid))
    }
}

/// Acquires (or lazily creates) the shared D3D11/D2D/DWrite device for `adapter`
/// (`None` = adapter owning the primary monitor).
pub fn acquire(
    adapter: Option<AdapterKey>,
    owner: GfxOwner,
) -> Result<(Arc<GfxDevice>, GfxLease), GfxError> {
    let target_luid = match adapter {
        Some(k) if !k.is_zero() => k,
        _ => resolve_primary_adapter().ok_or(GfxError::AdapterNotFound)?,
    };

    // Fast path: reuse existing live device under lock.
    {
        let mut guard = pool_cell().lock().unwrap_or_else(|e| e.into_inner());
        let is_live = guard
            .entries
            .get(&target_luid)
            .map(|e| e.device.is_alive())
            .unwrap_or(false);
        if is_live {
            let entry = guard.entries.get_mut(&target_luid).unwrap();
            entry.active_leases += 1;
            *entry.owners.entry(owner).or_insert(0) += 1;
            let lease = GfxLease {
                luid: target_luid,
                owner,
                generation: entry.generation,
                released: false,
            };
            return Ok((Arc::clone(&entry.device), lease));
        } else {
            guard.entries.remove(&target_luid);
        }
    }

    // Slow path: construct D3D11 + D2D + DWrite outside the pool lock.
    let created = Arc::new(create_device_for_adapter(target_luid, adapter.is_none())?);

    // Insert or merge if another thread raced to create the same adapter.
    let mut guard = pool_cell().lock().unwrap_or_else(|e| e.into_inner());
    let actual_luid = created.luid;
    if let Some(existing) = guard.entries.get_mut(&actual_luid) {
        if existing.device.is_alive() {
            existing.active_leases += 1;
            *existing.owners.entry(owner).or_insert(0) += 1;
            let lease = GfxLease {
                luid: actual_luid,
                owner,
                generation: existing.generation,
                released: false,
            };
            let dev = Arc::clone(&existing.device);
            drop(guard);
            // Drop our redundant newly-created device cleanly outside lock.
            trim_device(&created);
            return Ok((dev, lease));
        }
    }

    guard.generation = guard.generation.wrapping_add(1).max(1);
    let generation = guard.generation;
    let mut owners = HashMap::new();
    owners.insert(owner, 1);
    guard.entries.insert(
        actual_luid,
        PoolEntry {
            generation,
            device: Arc::clone(&created),
            active_leases: 1,
            owners,
        },
    );

    Ok((
        created,
        GfxLease {
            luid: actual_luid,
            owner,
            generation,
            released: false,
        },
    ))
}

fn create_device_for_adapter(
    target_luid: AdapterKey,
    allow_warp_fallback: bool,
) -> Result<GfxDevice, GfxError> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()
            .map_err(|e| GfxError::from_win32("CreateDXGIFactory1", e))?;

        let mut matched_adapter: Option<IDXGIAdapter1> = None;
        let mut idx: u32 = 0;
        loop {
            match factory.EnumAdapters1(idx) {
                Ok(adapter) => {
                    if let Ok(desc) = adapter.GetDesc1() {
                        if AdapterKey::from_luid(desc.AdapterLuid) == target_luid {
                            matched_adapter = Some(adapter);
                            break;
                        }
                    }
                    idx += 1;
                }
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(e) => return Err(GfxError::from_win32("IDXGIFactory1::EnumAdapters1", e)),
            }
        }

        let feature_levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        let mut d3d_opt: Option<ID3D11Device> = None;
        let mut ctx_opt: Option<ID3D11DeviceContext> = None;
        let mut actual_fl = D3D_FEATURE_LEVEL::default();

        let create_res = if let Some(adapter) = matched_adapter {
            let base_adapter: IDXGIAdapter = adapter.into();
            // When pAdapter != NULL, D3D11 requires D3D_DRIVER_TYPE_UNKNOWN.
            D3D11CreateDevice(
                &base_adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_opt),
                Some(&mut actual_fl),
                Some(&mut ctx_opt),
            )
        } else if allow_warp_fallback {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_opt),
                Some(&mut actual_fl),
                Some(&mut ctx_opt),
            )
        } else {
            return Err(GfxError::AdapterNotFound);
        };

        if let Err(err) = create_res {
            if allow_warp_fallback {
                d3d_opt = None;
                ctx_opt = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_opt),
                    Some(&mut actual_fl),
                    Some(&mut ctx_opt),
                )
                .map_err(|e| GfxError::from_win32("D3D11CreateDevice(WARP fallback)", e))?;
            } else {
                return Err(GfxError::from_win32("D3D11CreateDevice", err));
            }
        }

        let d3d = d3d_opt.ok_or_else(|| GfxError::Win32("D3D11CreateDevice returned null device".into()))?;
        let ctx = ctx_opt
            .ok_or_else(|| GfxError::Win32("D3D11CreateDevice returned null context".into()))?;

        // Mandatory thread safety for cross-thread sharing (Blueprint §1.2).
        let mt: ID3D10Multithread = d3d
            .cast()
            .map_err(|e| GfxError::from_win32("ID3D11Device::cast<ID3D10Multithread>", e))?;
        let _ = mt.SetMultithreadProtected(true);

        let dxgi: IDXGIDevice = d3d
            .cast()
            .map_err(|e| GfxError::from_win32("ID3D11Device::cast<IDXGIDevice>", e))?;

        let actual_luid = dxgi
            .GetAdapter()
            .ok()
            .and_then(|a| a.cast::<IDXGIAdapter1>().ok())
            .and_then(|a| a.GetDesc1().ok())
            .map(|d| AdapterKey::from_luid(d.AdapterLuid))
            .unwrap_or(target_luid);

        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)
                .map_err(|e| GfxError::from_win32("D2D1CreateFactory(MULTI_THREADED)", e))?;

        let d2d: ID2D1Device = d2d_factory
            .CreateDevice(&dxgi)
            .map_err(|e| GfxError::from_win32("ID2D1Factory1::CreateDevice", e))?;

        let dwrite: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            .map_err(|e| GfxError::from_win32("DWriteCreateFactory(SHARED)", e))?;

        Ok(GfxDevice {
            luid: actual_luid,
            d3d,
            ctx,
            dxgi,
            d2d_factory,
            d2d,
            dwrite,
        })
    }
}

/// Enumerates DXGI adapters that own active desktop outputs.
pub fn adapters_with_outputs() -> Vec<AdapterOutputs> {
    let mut result = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return result;
        };

        let mut adapter_index: u32 = 0;
        loop {
            let adapter = match factory.EnumAdapters1(adapter_index) {
                Ok(a) => a,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(_) => break,
            };

            let Ok(desc) = adapter.GetDesc1() else {
                adapter_index += 1;
                continue;
            };

            let adapter_key = AdapterKey::from_luid(desc.AdapterLuid);
            let is_software = (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0;

            let mut outputs = Vec::new();
            let mut output_index: u32 = 0;
            loop {
                let output = match adapter.EnumOutputs(output_index) {
                    Ok(o) => o,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                    Err(_) => break,
                };

                if let Ok(odesc) = output.GetDesc() {
                    let attached = odesc.AttachedToDesktop.as_bool();
                    if attached {
                        let r = odesc.DesktopCoordinates;
                        outputs.push(OutputDescriptor {
                            adapter: adapter_key,
                            output_index,
                            hmonitor: odesc.Monitor.0 as isize,
                            desktop_rect: PixelRect::new(r.left, r.top, r.right, r.bottom),
                            device_name: utf16_nul_to_string(&odesc.DeviceName),
                            rotation: Rotation::from_dxgi(odesc.Rotation),
                            attached_to_desktop: attached,
                        });
                    }
                }
                output_index += 1;
            }

            if !outputs.is_empty() && (!is_software || result.is_empty()) {
                result.push(AdapterOutputs {
                    adapter: adapter_key,
                    adapter_index,
                    description: utf16_nul_to_string(&desc.Description),
                    outputs,
                });
            }

            adapter_index += 1;
        }
    }
    result
}

/// Hints DXGI to trim driver-retained GPU memory for `device` (`M5`/`MEDIUM-1`: flushes deferred
/// D3D11 destruction queues before `IDXGIDevice3::Trim()` without calling `ClearState()`, which
/// would be unsafe on a live shared immediate context).
pub fn trim_device(device: &GfxDevice) {
    unsafe {
        device.ctx.Flush();
        if let Ok(dxgi3) = device.dxgi.cast::<IDXGIDevice3>() {
            dxgi3.Trim();
        }
    }
}

/// Invalidates all pooled devices (e.g. `DXGI_ERROR_DEVICE_REMOVED`, `WM_DISPLAYCHANGE`, shutdown).
/// Existing `GfxLease`s remain safe to drop and will not corrupt newer pool generations.
pub fn invalidate_all(reason: InvalidateReason) {
    let drained: Vec<Arc<GfxDevice>> = {
        let mut guard = pool_cell().lock().unwrap_or_else(|e| e.into_inner());
        guard.generation = guard.generation.wrapping_add(1).max(1);
        guard.last_invalidate = Some(reason);
        guard
            .entries
            .drain()
            .map(|(_, entry)| entry.device)
            .collect()
    };

    for dev in drained {
        trim_device(&dev);
    }
}

/// Number of currently pooled adapter devices (0 when tools are OFF or all leases are dropped).
pub fn active_device_count() -> usize {
    match POOL.get() {
        Some(cell) => cell
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .len(),
        None => 0,
    }
}

/// Active lease count for `adapter` (or total across all adapters if `None`).
pub fn active_lease_count(adapter: Option<AdapterKey>) -> usize {
    let Some(cell) = POOL.get() else {
        return 0;
    };
    let guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    match adapter {
        Some(key) => guard
            .entries
            .get(&key)
            .map(|e| e.active_leases)
            .unwrap_or(0),
        None => guard.entries.values().map(|e| e.active_leases).sum(),
    }
}

fn utf16_nul_to_string(slice: &[u16]) -> String {
    let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..len])
}

#[cfg(test)]
pub(crate) fn pool_test_rwlock() -> &'static std::sync::RwLock<()> {
    static LOCK: OnceLock<std::sync::RwLock<()>> = OnceLock::new();
    LOCK.get_or_init(|| std::sync::RwLock::new(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_key_luid_roundtrip() {
        let luid = LUID {
            LowPart: 0xDEAD_BEEF,
            HighPart: 0x0012_3456,
        };
        let key = AdapterKey::from_luid(luid);
        let back = key.to_luid();
        assert_eq!(back.LowPart, luid.LowPart);
        assert_eq!(back.HighPart, luid.HighPart);

        let neg_luid = LUID {
            LowPart: 0xFFFF_FFFF,
            HighPart: -42,
        };
        let neg_key = AdapterKey::from_luid(neg_luid);
        let neg_back = neg_key.to_luid();
        assert_eq!(neg_back.LowPart, neg_luid.LowPart);
        assert_eq!(neg_back.HighPart, neg_luid.HighPart);
    }

    #[test]
    fn acquire_shares_device_and_zero_leak_drops_cleanly() {
        let _exclusive = pool_test_rwlock().write().unwrap_or_else(|e| e.into_inner());
        invalidate_all(InvalidateReason::Shutdown);
        assert_eq!(active_device_count(), 0);
        assert_eq!(active_lease_count(None), 0);

        let (dev1, lease1) =
            acquire(None, GfxOwner::WindowSnap).expect("acquire primary adapter for WindowSnap");
        assert!(dev1.is_alive());
        assert_eq!(active_device_count(), 1);
        assert_eq!(active_lease_count(Some(dev1.luid)), 1);

        let (dev2, lease2) = acquire(Some(dev1.luid), GfxOwner::Screenshots)
            .expect("second acquire shares same adapter device");
        assert!(Arc::ptr_eq(&dev1, &dev2), "same adapter must share one GfxDevice");
        assert_eq!(active_device_count(), 1);
        assert_eq!(active_lease_count(Some(dev1.luid)), 2);

        // Per-thread D2D context & DComp device creation succeed on shared device.
        let _d2d_ctx = dev1.create_d2d_context().expect("create_d2d_context");
        let _dcomp = dev1.create_dcomp_device().expect("create_dcomp_device");
        trim_device(&dev1);

        drop(lease1);
        assert_eq!(active_device_count(), 1);
        assert_eq!(active_lease_count(Some(dev1.luid)), 1);

        drop(lease2);
        assert_eq!(active_device_count(), 0);
        assert_eq!(active_lease_count(None), 0);
    }

    #[test]
    fn invalidate_all_isolates_stale_leases_from_new_generation() {
        let _exclusive = pool_test_rwlock().write().unwrap_or_else(|e| e.into_inner());
        invalidate_all(InvalidateReason::Shutdown);

        let (old_dev, old_lease) =
            acquire(None, GfxOwner::Screenshots).expect("acquire old generation");
        assert!(old_lease.is_current(), "fresh lease must match current generation");
        let luid = old_dev.luid;
        invalidate_all(InvalidateReason::DisplayChange);
        assert!(
            !old_lease.is_current(),
            "stale lease must report !is_current() after invalidate_all"
        );
        assert_eq!(active_device_count(), 0);

        let (new_dev, new_lease) =
            acquire(Some(luid), GfxOwner::Screenshots).expect("acquire new generation");
        assert!(new_lease.is_current(), "new generation lease must be current");
        assert!(!Arc::ptr_eq(&old_dev, &new_dev));
        assert_eq!(active_lease_count(Some(luid)), 1);

        // Dropping the old-generation lease must NOT decrement the new-generation entry!
        drop(old_lease);
        assert_eq!(active_device_count(), 1);
        assert_eq!(active_lease_count(Some(luid)), 1);

        drop(new_lease);
        assert_eq!(active_device_count(), 0);
    }

    #[test]
    fn adapters_with_outputs_enumerates_live_monitors() {
        let list = adapters_with_outputs();
        assert!(
            !list.is_empty(),
            "expected at least one DXGI adapter with an attached output"
        );
        let total_outputs: usize = list.iter().map(|a| a.outputs.len()).sum();
        assert!(total_outputs >= 1);
    }
}
