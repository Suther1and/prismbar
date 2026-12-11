use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{
    implement, IUnknown, IUnknownImpl, BSTR, GUID, HRESULT, Interface, PCWSTR, PWSTR, VARIANT,
};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, BOOL, DISP_E_MEMBERNOTFOUND, DISP_E_UNKNOWNNAME,
    E_FAIL, E_NOINTERFACE, E_NOTIMPL, E_POINTER, E_UNEXPECTED, ERROR_IO_PENDING,
    ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, HWND, INVALID_HANDLE_VALUE,
    LPARAM, LRESULT, RECT, SHANDLE_PTR, S_OK, VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE,
    WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch, IDispatch_Impl,
    IServiceProvider, IServiceProvider_Impl, IStream, ITypeInfo, CLSCTX_ALL, CLSCTX_LOCAL_SERVER,
    COINIT_APARTMENTTHREADED, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows::Win32::System::Ole::{IOleWindow, IOleWindow_Impl, OLEMENUGROUPWIDTHS};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, SetNamedPipeHandleState, WaitNamedPipeW, NAMED_PIPE_MODE,
    PIPE_READMODE_MESSAGE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryInfoKeyW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE,
    REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW,
    SetEvent, WaitForMultipleObjects, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Variant::InitVariantFromBuffer;
use windows::Win32::UI::Controls::{LPFNSVADDPROPSHEETPAGE, TBBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IFolderView, IPersistFolder2, IShellBrowser, IShellBrowser_Impl, IShellItem,
    IShellView, IShellView_Impl, IShellWindows, IWebBrowser, IWebBrowserApp, IWebBrowserApp_Impl,
    IWebBrowser_Impl, SHChangeNotify, SHCreateItemFromIDList, SHCreateItemFromParsingName,
    SHGetDesktopFolder, SHGetIDListFromObject, SHGetKnownFolderIDList, SHGetKnownFolderPath,
    SHParseDisplayName, ShellWindows, FOLDERSETTINGS, ILCombine, ILFindLastID, ILGetSize,
    ILIsEqual, ILIsParent, KNOWN_FOLDER_FLAG, SBSP_ABSOLUTE, SBSP_SAMEBROWSER, SHCNE_ASSOCCHANGED,
    SHCNF_IDLIST, SID_STopLevelBrowser, SIGDN_DESKTOPABSOLUTEPARSING, SVSI_EDIT,
    SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_BROWSER, _SVGIO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetMessageW, GetShellWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer, SetWindowLongPtrW,
    TranslateMessage, CREATESTRUCTW, GWLP_USERDATA, HMENU, MSG, WM_APP, WM_CLOSE, WM_CREATE,
    WM_DESTROY, WM_NCCREATE, WM_NCDESTROY, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use crate::win_shell::wide;

pub const OPEN_FOLDER_PIPE_PREFIX: &str = r"\\.\pipe\PrismBar_OpenFolder_";
const OPEN_FOLDER_CLASS_NAME: &str = "PrismBarOpenFolderReceiverWnd";
const ID_TIMER_INITIAL: usize = 101;
const ID_TIMER_GRACE: usize = 102;
const ID_TIMER_SETTLE: usize = 103;
const WM_APP_ARM_SETTLE: u32 = WM_APP + 1;
const INITIAL_SELECT_WAIT_MS: u32 = 140;
const MULTI_SELECT_SETTLE_MS: u32 = 25;
const LATE_SELECT_GRACE_MS: u32 = 4_000;
const PIPE_IO_TIMEOUT_MS: u32 = 1_500;
const PIPE_BUF_BYTES: u32 = 16 * 1024;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const HKCU_FOLDER_SHELL: &str = r"Software\Classes\Folder\shell";
const HKCU_DIRECTORY_SHELL: &str = r"Software\Classes\Directory\shell";
const HKCU_FOLDER_OPEN_CMD: &str = r"Software\Classes\Folder\shell\open\command";
const HKCU_FOLDER_EXPLORE_CMD: &str = r"Software\Classes\Folder\shell\explore\command";
const HKCU_WINE_CLSID_ROOT: &str = r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
const HKCU_WINE_CLSID_CMD: &str =
    r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command";
const HKCU_BACKUP_ROOT: &str = r"Software\PrismBar\DefaultExplorerBackup";

static PIPE_SERVER_RUNNING: AtomicBool = AtomicBool::new(false);
static PIPE_SERVER_STOP: AtomicBool = AtomicBool::new(false);
static PIPE_STOP_EVENT: AtomicIsize = AtomicIsize::new(0);

// ======================= CLI PARSING & PURE ROUTING =======================

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenFolderCli {
    NotOpenFolder,
    OpenFolder { target: Option<String> },
    UnregisterDefaultExplorer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenFolderRoute {
    ObsidianVirtual(String),
    FilesystemFolder(String),
    NativeExplorer(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OpenFolderPipeRequest {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub select_file: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub select_files: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub graceful_exit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct OpenFolderPipeAck {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Parses `--open-folder [target]` and `--unregister-default-explorer` CLI flags before WebView2
/// startup so external folder / `SHOpenFolderAndSelectItems` calls execute in ~5-25 ms.
pub fn parse_open_folder_cli_args(args: &[String]) -> OpenFolderCli {
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--unregister-default-explorer" {
            return OpenFolderCli::UnregisterDefaultExplorer;
        }
        if arg == "--open-folder" {
            let rest: Vec<&str> = iter.map(String::as_str).collect();
            let joined = if rest.is_empty() {
                None
            } else {
                let raw = rest.join(" ");
                let cleaned = sanitize_shell_folder_arg(&raw);
                (!cleaned.is_empty()).then_some(cleaned)
            };
            return OpenFolderCli::OpenFolder { target: joined };
        }
        if let Some(val) = arg.strip_prefix("--open-folder=") {
            let cleaned = sanitize_shell_folder_arg(val);
            return OpenFolderCli::OpenFolder {
                target: (!cleaned.is_empty()).then_some(cleaned),
            };
        }
    }
    OpenFolderCli::NotOpenFolder
}

/// Sanitizes `%1` arguments passed via `HKCU\Software\Classes\Folder\shell\open\command`.
/// Windows command-line quoting turns `"C:\"` into `C:"` (escaped trailing quote), so we strip
/// stray quotes and normalize bare drive specs (`C:` -> `C:\`).
pub fn sanitize_shell_folder_arg(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let cleaned = trimmed.trim_end_matches('"').trim();
    let bytes = cleaned.as_bytes();
    if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("{}\\", cleaned.to_ascii_uppercase());
    }
    cleaned.to_string()
}

/// Classifies an incoming folder/shell argument into Obsidian virtual URI, filesystem directory,
/// or native Windows Explorer passthrough (Control Panel, GodMode, Printers, Fonts, etc.).
pub fn classify_open_folder_target(raw: Option<&str>) -> OpenFolderRoute {
    let Some(s) = raw.map(sanitize_shell_folder_arg).filter(|v| !v.is_empty()) else {
        return OpenFolderRoute::ObsidianVirtual("explorer://newtab".to_string());
    };
    let low = s.to_ascii_lowercase();

    // Known Obsidian Explorer virtual folders
    if low.contains("{645ff040-5081-101b-9f08-00aa002f954e}") || low == "shell:recyclebinfolder" {
        return OpenFolderRoute::ObsidianVirtual("explorer://trash".to_string());
    }
    if low.contains("{f02c1a0d-be21-4350-88b0-7367fc96ef3c}")
        || low.contains("{208d2c60-3aea-1069-a2d7-08002b30309d}")
        || low == "shell:networkplacesfolder"
    {
        return OpenFolderRoute::ObsidianVirtual("explorer://network".to_string());
    }
    if low.contains("{20d04fe0-3aea-1069-a2d8-08002b30309d}")
        || low.contains("{f874310e-b6b7-47dc-bc84-b9e6b38f5903}")
        || low.contains("{5e5f29ce-e0a8-49d3-af32-7a7bdc173478}")
        || low == "shell:mycomputerfolder"
    {
        return OpenFolderRoute::ObsidianVirtual("explorer://newtab".to_string());
    }

    // Control Panel, GodMode, Printers, Network Connections, Fonts, or any other shell:::{CLSID}
    if low.starts_with("::{")
        || low.starts_with("shell:")
        || low.contains("{26ee0668-a00a-44d7-9371-beb064c98683}")
        || low.contains("{21ec2020-3aea-1069-a2dd-08002b30309d}")
        || low.contains("{ed7ba470-8e54-465e-825c-99712043e01c}")
    {
        return OpenFolderRoute::NativeExplorer(s);
    }

    OpenFolderRoute::FilesystemFolder(s)
}

/// Returns `true` when a registry command value belongs to PrismBar/TestBar so unregistration
/// never deletes keys owned by another third-party file manager.
pub fn is_prismbar_registry_command(cmd: &str) -> bool {
    let low = cmd.to_ascii_lowercase();
    (low.contains("prismbar") || low.contains("testbar")) && low.contains("--open-folder")
}

pub fn build_open_folder_pipe_name(user_sid: &str) -> Result<String, String> {
    let sid = crate::elevated_helper::validate_windows_sid(user_sid)?;
    Ok(format!("{OPEN_FOLDER_PIPE_PREFIX}{sid}"))
}

// ======================= HKCU DEFAULT FILE MANAGER REGISTRATION =======================

fn write_hkcu_command_key(subkey: &str, command_value: &str) -> Result<(), String> {
    unsafe {
        let subkey_w = wide(subkey);
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if status.is_err() {
            return Err(format!("RegCreateKeyExW({subkey}) failed: {status:?}"));
        }

        let cmd_w = wide(command_value);
        let cmd_bytes = std::slice::from_raw_parts(cmd_w.as_ptr() as *const u8, cmd_w.len() * 2);
        let r1 = RegSetValueExW(hkey, PCWSTR::null(), 0, REG_SZ, Some(cmd_bytes));

        let del_name = wide("DelegateExecute");
        let empty_w = wide("");
        let empty_bytes =
            std::slice::from_raw_parts(empty_w.as_ptr() as *const u8, empty_w.len() * 2);
        let r2 = RegSetValueExW(
            hkey,
            PCWSTR(del_name.as_ptr()),
            0,
            REG_SZ,
            Some(empty_bytes),
        );

        let _ = RegCloseKey(hkey);
        if r1.is_err() {
            return Err(format!("RegSetValueExW(default, {subkey}) failed: {r1:?}"));
        }
        if r2.is_err() {
            return Err(format!(
                "RegSetValueExW(DelegateExecute, {subkey}) failed: {r2:?}"
            ));
        }
        Ok(())
    }
}

fn read_hkcu_string_value(subkey: &str, value_name: Option<&str>) -> Option<String> {
    unsafe {
        let subkey_w = wide(subkey);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let val_w = value_name.map(wide);
        let val_ptr = val_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let mut buf = [0u16; 1024];
        let mut byte_len = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            val_ptr,
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        if byte_len < 2 {
            return Some(String::new());
        }
        let u16_len = (byte_len as usize / 2).min(buf.len());
        let end = buf[..u16_len]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(u16_len);
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

fn read_hkcu_default_string(subkey: &str) -> Option<String> {
    read_hkcu_string_value(subkey, None)
}

fn write_hkcu_string_value(subkey: &str, value_name: Option<&str>, val: &str) -> Result<(), String> {
    unsafe {
        let subkey_w = wide(subkey);
        let mut hkey = HKEY::default();
        let status = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        );
        if status.is_err() {
            return Err(format!("RegCreateKeyExW({subkey}) failed: {status:?}"));
        }
        let val_name_w = value_name.map(wide);
        let val_name_ptr = val_name_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let data_w = wide(val);
        let data_bytes = std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * 2);
        let res = RegSetValueExW(hkey, val_name_ptr, 0, REG_SZ, Some(data_bytes));
        let _ = RegCloseKey(hkey);
        if res.is_err() {
            return Err(format!("RegSetValueExW({subkey}) failed: {res:?}"));
        }
        Ok(())
    }
}

fn delete_hkcu_value(subkey: &str, value_name: Option<&str>) {
    unsafe {
        let subkey_w = wide(subkey);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .is_err()
        {
            return;
        }
        let val_name_w = value_name.map(wide);
        let val_name_ptr = val_name_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or(PCWSTR::null());
        let _ = RegDeleteValueW(hkey, val_name_ptr);
        let _ = RegCloseKey(hkey);
    }
}

fn backup_hkcu_command_if_foreign(backup_root: &str, slot: &str, target_subkey: &str) {
    let backup_subkey = format!("{backup_root}\\{slot}");
    let prev_default = read_hkcu_string_value(target_subkey, None);
    let prev_delegate = read_hkcu_string_value(target_subkey, Some("DelegateExecute"));
    if prev_default
        .as_deref()
        .is_some_and(is_prismbar_registry_command)
    {
        return;
    }
    // Whatever is there now belongs to someone else (or nobody), so an older snapshot is stale.
    delete_hkcu_value(&backup_subkey, Some("backed_up"));
    delete_hkcu_value(&backup_subkey, Some("prev_default"));
    delete_hkcu_value(&backup_subkey, Some("prev_delegate"));
    if prev_default.is_none() && prev_delegate.is_none() {
        delete_hkcu_key_if_empty(&backup_subkey);
        return;
    }
    let _ = write_hkcu_string_value(&backup_subkey, Some("backed_up"), "1");
    if let Some(def) = prev_default {
        let _ = write_hkcu_string_value(&backup_subkey, Some("prev_default"), &def);
    }
    if let Some(del) = prev_delegate {
        let _ = write_hkcu_string_value(&backup_subkey, Some("prev_delegate"), &del);
    }
}

fn restore_or_remove_hkcu_command(backup_root: &str, slot: &str, target_subkey: &str) -> bool {
    if !read_hkcu_default_string(target_subkey)
        .is_some_and(|cmd| is_prismbar_registry_command(&cmd))
    {
        return false;
    }
    let backup_subkey = format!("{backup_root}\\{slot}");
    if read_hkcu_string_value(&backup_subkey, Some("backed_up")).is_some() {
        if let Some(prev_def) = read_hkcu_string_value(&backup_subkey, Some("prev_default")) {
            let _ = write_hkcu_string_value(target_subkey, None, &prev_def);
        } else {
            delete_hkcu_value(target_subkey, None);
        }
        if let Some(prev_del) = read_hkcu_string_value(&backup_subkey, Some("prev_delegate")) {
            let _ = write_hkcu_string_value(target_subkey, Some("DelegateExecute"), &prev_del);
        } else {
            delete_hkcu_value(target_subkey, Some("DelegateExecute"));
        }
        delete_hkcu_value(&backup_subkey, Some("backed_up"));
        delete_hkcu_value(&backup_subkey, Some("prev_default"));
        delete_hkcu_value(&backup_subkey, Some("prev_delegate"));
        delete_hkcu_key_if_empty(&backup_subkey);
        delete_hkcu_key_if_empty(backup_root);
        return true;
    }

    // No prior third-party command existed: remove ONLY PrismBar's values and prune empty keys.
    delete_hkcu_value(target_subkey, None);
    delete_hkcu_value(target_subkey, Some("DelegateExecute"));
    delete_hkcu_key_if_empty(target_subkey);
    true
}

fn delete_hkcu_key_if_empty(subkey: &str) {
    unsafe {
        let subkey_w = wide(subkey);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return;
        }
        let mut subkeys = 0u32;
        let mut values = 0u32;
        let ok = RegQueryInfoKeyW(
            hkey,
            PWSTR::null(),
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && subkeys == 0 && values == 0 {
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()));
        }
    }
}

#[cfg(test)]
fn backup_hkcu_shell_default(backup_root: &str, slot: &str, shell_subkey: &str) {
    let backup_subkey = format!("{backup_root}\\{slot}");
    let prev = read_hkcu_default_string(shell_subkey);
    let owned = read_hkcu_string_value(&backup_subkey, Some("owned")).is_some();
    if owned
        && prev
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("open"))
    {
        return;
    }
    // The verb is no longer ours, so an older snapshot is stale.
    delete_hkcu_value(&backup_subkey, Some("prev_default"));
    let _ = write_hkcu_string_value(&backup_subkey, Some("owned"), "1");
    if let Some(val) = prev.filter(|s| !s.is_empty()) {
        let _ = write_hkcu_string_value(&backup_subkey, Some("prev_default"), &val);
    }
}

fn restore_or_remove_hkcu_shell_default(
    backup_root: &str,
    slot: &str,
    shell_subkey: &str,
) -> bool {
    let backup_subkey = format!("{backup_root}\\{slot}");
    if read_hkcu_string_value(&backup_subkey, Some("owned")).is_none() {
        return false;
    }
    let current = read_hkcu_default_string(shell_subkey);
    let mut changed = false;
    let prismbar_owns_current = current.is_none()
        || current
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case("open"));
    if prismbar_owns_current {
        if let Some(prev) = read_hkcu_string_value(&backup_subkey, Some("prev_default")) {
            let _ = write_hkcu_string_value(shell_subkey, None, &prev);
            changed = true;
        } else if current.is_some() {
            delete_hkcu_value(shell_subkey, None);
            changed = true;
        }
    }
    delete_hkcu_value(&backup_subkey, Some("owned"));
    delete_hkcu_value(&backup_subkey, Some("prev_default"));
    delete_hkcu_key_if_empty(&backup_subkey);
    delete_hkcu_key_if_empty(backup_root);
    changed
}

/// Ensures `HKCU\Software\Classes\Folder\shell` has NO `(Default)` value (returning
/// `HKCR\Folder\shell (Default)` to stock Windows `(value not set)` so T3 Code's handler check
/// classifies `Folder` as `'stock'` and passes the exact full file path, while `open\command` &
/// `explore\command` still intercept all folder opens & `SHOpenFolderAndSelectItems`!).
/// - Cleans up PrismBar's own legacy `"open"` `(Default)` value (and retires any empty backup).
/// - Backs up any foreign third-party `(Default)` verb before deleting it so unregister restores it.
fn clear_and_backup_hkcu_shell_default(backup_root: &str, slot: &str, shell_subkey: &str) {
    let backup_subkey = format!("{backup_root}\\{slot}");
    let current = read_hkcu_default_string(shell_subkey);
    let owned = read_hkcu_string_value(&backup_subkey, Some("owned")).is_some();

    match current.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => {
            // Already `(value not set)`: keep any backed-up foreign verb for unregister, drop empty slot.
            if owned && read_hkcu_string_value(&backup_subkey, Some("prev_default")).is_none() {
                delete_hkcu_value(&backup_subkey, Some("owned"));
                delete_hkcu_key_if_empty(&backup_subkey);
                delete_hkcu_key_if_empty(backup_root);
            }
        }
        Some(val) if val.eq_ignore_ascii_case("open") => {
            // Legacy PrismBar `"open"` default: remove `(Default)` value; keep `prev_default` if one was saved.
            delete_hkcu_value(shell_subkey, None);
            if owned && read_hkcu_string_value(&backup_subkey, Some("prev_default")).is_none() {
                delete_hkcu_value(&backup_subkey, Some("owned"));
                delete_hkcu_key_if_empty(&backup_subkey);
                delete_hkcu_key_if_empty(backup_root);
            }
        }
        Some(foreign) => {
            // Foreign third-party default verb: snapshot it cleanly, then delete `(Default)`.
            let _ = write_hkcu_string_value(&backup_subkey, Some("owned"), "1");
            let _ = write_hkcu_string_value(&backup_subkey, Some("prev_default"), foreign);
            delete_hkcu_value(shell_subkey, None);
        }
    }
}

/// Registers Obsidian Explorer as the per-user (`HKCU\Software\Classes`) default folder handler
/// using the `files-community/Files` zero-DLL-injection shell registration (`Folder\shell\open`,
/// `Folder\shell\explore`, and `CLSID\{52205fd8-...}`).
/// Intentionally leaves BOTH `Folder\shell (Default)` and `Directory\shell (Default)` unset
/// (`(value not set)` / stock Windows `"none"`): Windows 11 resolves `Folder`'s default verb to
/// `open` (routing straight to our `Folder\shell\open\command` with empty `DelegateExecute`),
/// while apps like T3 Code classify both `Folder` and `Directory` as `'stock'` and pass exact
/// full file paths via `SHOpenFolderAndSelectItems` / `showItemInFolder` instead of stripping
/// filenames to parent directories.
pub fn register_default_file_manager() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Не удалось определить путь к prismbar.exe: {e}"))?;
    let exe_str = exe.to_string_lossy();
    let open_cmd = format!("\"{exe_str}\" --open-folder \"%1\"");
    let new_win_cmd = format!("\"{exe_str}\" --open-folder");

    // Clean up any legacy `Directory\shell (default) = "open"` override from earlier builds so
    // `HKCR\Directory\shell` stays at stock Windows `"none"` without touching unrelated subkeys.
    let _ = restore_or_remove_hkcu_shell_default(
        HKCU_BACKUP_ROOT,
        "directory_shell_default",
        HKCU_DIRECTORY_SHELL,
    );
    delete_hkcu_key_if_empty(r"Software\Classes\Directory\shell");
    delete_hkcu_key_if_empty(r"Software\Classes\Directory");

    // Ensure `HKCU\Software\Classes\Folder\shell` has NO `(Default)` value (removing our legacy
    // `"open"` override and backing up/removing any foreign default verb).
    clear_and_backup_hkcu_shell_default(
        HKCU_BACKUP_ROOT,
        "folder_shell_default",
        HKCU_FOLDER_SHELL,
    );
    backup_hkcu_command_if_foreign(HKCU_BACKUP_ROOT, "folder_open", HKCU_FOLDER_OPEN_CMD);
    backup_hkcu_command_if_foreign(HKCU_BACKUP_ROOT, "folder_explore", HKCU_FOLDER_EXPLORE_CMD);
    backup_hkcu_command_if_foreign(HKCU_BACKUP_ROOT, "wine_clsid", HKCU_WINE_CLSID_CMD);

    if let Err(err) = write_hkcu_command_key(HKCU_FOLDER_OPEN_CMD, &open_cmd)
        .and_then(|()| write_hkcu_command_key(HKCU_FOLDER_EXPLORE_CMD, &open_cmd))
        .and_then(|()| write_hkcu_command_key(HKCU_WINE_CLSID_CMD, &new_win_cmd))
    {
        unregister_default_file_manager();
        return Err(err);
    }

    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    Ok(())
}

/// Cleanly restores any backed-up third-party handler or removes ONLY PrismBar's own
/// `HKCU\Software\Classes` values, pruning empty parent keys without touching unrelated subkeys.
pub fn unregister_default_file_manager() {
    let mut changed = false;
    changed |= restore_or_remove_hkcu_shell_default(
        HKCU_BACKUP_ROOT,
        "folder_shell_default",
        HKCU_FOLDER_SHELL,
    );
    changed |= restore_or_remove_hkcu_shell_default(
        HKCU_BACKUP_ROOT,
        "directory_shell_default",
        HKCU_DIRECTORY_SHELL,
    );
    changed |= restore_or_remove_hkcu_command(HKCU_BACKUP_ROOT, "folder_open", HKCU_FOLDER_OPEN_CMD);
    changed |=
        restore_or_remove_hkcu_command(HKCU_BACKUP_ROOT, "folder_explore", HKCU_FOLDER_EXPLORE_CMD);
    changed |= restore_or_remove_hkcu_command(HKCU_BACKUP_ROOT, "wine_clsid", HKCU_WINE_CLSID_CMD);

    delete_hkcu_key_if_empty(r"Software\Classes\Folder\shell\open");
    delete_hkcu_key_if_empty(r"Software\Classes\Folder\shell\explore");
    delete_hkcu_key_if_empty(r"Software\Classes\Folder\shell");
    delete_hkcu_key_if_empty(r"Software\Classes\Folder");
    delete_hkcu_key_if_empty(r"Software\Classes\Directory\shell");
    delete_hkcu_key_if_empty(r"Software\Classes\Directory");
    delete_hkcu_key_if_empty(
        r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow",
    );
    delete_hkcu_key_if_empty(
        r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell",
    );
    delete_hkcu_key_if_empty(HKCU_WINE_CLSID_ROOT);
    delete_hkcu_key_if_empty(HKCU_BACKUP_ROOT);
    delete_hkcu_key_if_empty(r"Software\PrismBar");

    if changed {
        unsafe {
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
    }
}

/// Synchronizes HKCU default file manager registration with the user's Explorer replacement toggle.
pub fn sync_default_file_manager_registration(enabled: bool) {
    if enabled {
        let _ = register_default_file_manager();
    } else {
        unregister_default_file_manager();
    }
}

// ======================= NAMED PIPE BRIDGE (MAIN <-> --open-folder) =======================

fn create_user_restricted_pipe_server(pipe_name: &str, user_sid: &str) -> Result<HANDLE, String> {
    let sddl = crate::elevated_helper::build_pipe_sddl(user_sid)?;
    let sddl_w = wide(&sddl);
    let pipe_w = wide(pipe_name);

    unsafe {
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_w.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| format!("ConvertStringSecurityDescriptor failed: {e}"))?;

        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: BOOL(0),
        };

        let handle = CreateNamedPipeW(
            PCWSTR(pipe_w.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            8,
            PIPE_BUF_BYTES,
            PIPE_BUF_BYTES,
            0,
            Some(&sa),
        );

        let _ = LocalFree(HLOCAL(sd.0));

        if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
            return Err(format!("CreateNamedPipeW failed: {:?}", GetLastError()));
        }
        Ok(handle)
    }
}

unsafe fn overlapped_read_message(pipe: HANDLE, buf: &mut [u8], timeout_ms: u32) -> Option<usize> {
    let Ok(evt) = CreateEventW(None, true, false, PCWSTR::null()) else {
        return None;
    };
    let mut ov = OVERLAPPED {
        hEvent: evt,
        ..Default::default()
    };
    let mut read_bytes = 0u32;
    let res = ReadFile(pipe, Some(buf), None, Some(&mut ov));
    let out = match res {
        Ok(()) => {
            if GetOverlappedResult(pipe, &ov, &mut read_bytes, false).is_ok() {
                Some(read_bytes as usize)
            } else {
                None
            }
        }
        Err(e) if e.code() == HRESULT::from_win32(ERROR_IO_PENDING.0) => {
            if WaitForSingleObject(evt, timeout_ms) == WAIT_OBJECT_0 {
                if GetOverlappedResult(pipe, &ov, &mut read_bytes, false).is_ok() {
                    Some(read_bytes as usize)
                } else {
                    None
                }
            } else {
                let _ = CancelIoEx(pipe, Some(&ov));
                let mut dummy = 0u32;
                let _ = GetOverlappedResult(pipe, &ov, &mut dummy, true);
                None
            }
        }
        Err(_) => None,
    };
    let _ = CloseHandle(evt);
    out
}

unsafe fn overlapped_write_message(pipe: HANDLE, data: &[u8], timeout_ms: u32) -> bool {
    let Ok(evt) = CreateEventW(None, true, false, PCWSTR::null()) else {
        return false;
    };
    let mut ov = OVERLAPPED {
        hEvent: evt,
        ..Default::default()
    };
    let mut written = 0u32;
    let res = WriteFile(pipe, Some(data), None, Some(&mut ov));
    let ok = match res {
        Ok(()) => {
            GetOverlappedResult(pipe, &ov, &mut written, false).is_ok()
                && written as usize == data.len()
        }
        Err(e) if e.code() == HRESULT::from_win32(ERROR_IO_PENDING.0) => {
            if WaitForSingleObject(evt, timeout_ms) == WAIT_OBJECT_0 {
                GetOverlappedResult(pipe, &ov, &mut written, false).is_ok()
                    && written as usize == data.len()
            } else {
                let _ = CancelIoEx(pipe, Some(&ov));
                let mut dummy = 0u32;
                let _ = GetOverlappedResult(pipe, &ov, &mut dummy, true);
                false
            }
        }
        Err(_) => false,
    };
    let _ = CloseHandle(evt);
    ok
}

fn is_pipe_client_same_exe(pipe: HANDLE) -> bool {
    unsafe {
        let mut client_pid = 0u32;
        if GetNamedPipeClientProcessId(pipe, &mut client_pid).is_err() || client_pid == 0 {
            return false;
        }
        let Ok(self_exe) = std::env::current_exe() else {
            return false;
        };
        let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, client_pid)
        else {
            return false;
        };
        if proc_handle.is_invalid() {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(proc_handle);
        if !ok || len == 0 {
            return false;
        }
        let client_exe = String::from_utf16_lossy(&buf[..len as usize]);
        crate::elevated_helper::normalize_canonical_exe_path(&client_exe)
            == crate::elevated_helper::normalize_canonical_exe_path(&self_exe.to_string_lossy())
    }
}

/// Starts the overlapped, bounded-timeout background Named Pipe listener inside the main running
/// PrismBar process so `prismbar.exe --open-folder` hands off folder/file selections in `< 10 ms`
/// and receives an honest validated ACK (never hanging on stalled clients).
pub fn start_open_folder_pipe_server<F>(on_request: F)
where
    F: Fn(OpenFolderPipeRequest) -> Result<(), String> + Send + Sync + 'static,
{
    if PIPE_SERVER_RUNNING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    PIPE_SERVER_STOP.store(false, Ordering::SeqCst);

    let Ok(user_sid) = crate::elevated_helper::current_user_sid_string() else {
        PIPE_SERVER_RUNNING.store(false, Ordering::SeqCst);
        return;
    };
    let Ok(pipe_name) = build_open_folder_pipe_name(&user_sid) else {
        PIPE_SERVER_RUNNING.store(false, Ordering::SeqCst);
        return;
    };
    let stop_evt = match unsafe { CreateEventW(None, true, false, PCWSTR::null()) } {
        Ok(h) => h,
        Err(_) => {
            PIPE_SERVER_RUNNING.store(false, Ordering::SeqCst);
            return;
        }
    };
    let stop_evt_raw = stop_evt.0 as isize;
    PIPE_STOP_EVENT.store(stop_evt_raw, Ordering::SeqCst);

    let handler = Arc::new(on_request);

    let spawn_res = std::thread::Builder::new()
        .name("prismbar-open-folder-pipe".to_string())
        .spawn(move || {
            struct Guard(isize);
            impl Drop for Guard {
                fn drop(&mut self) {
                    PIPE_STOP_EVENT.store(0, Ordering::SeqCst);
                    PIPE_SERVER_RUNNING.store(false, Ordering::SeqCst);
                    if self.0 != 0 {
                        unsafe {
                            let _ = CloseHandle(HANDLE(self.0 as *mut c_void));
                        }
                    }
                }
            }
            let _guard = Guard(stop_evt_raw);
            let stop_handle = HANDLE(stop_evt_raw as *mut c_void);

            while !PIPE_SERVER_STOP.load(Ordering::Acquire) {
                let Ok(pipe) = create_user_restricted_pipe_server(&pipe_name, &user_sid) else {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    continue;
                };
                let connected = unsafe {
                    let Ok(conn_evt) = CreateEventW(None, true, false, PCWSTR::null()) else {
                        let _ = CloseHandle(pipe);
                        continue;
                    };
                    let mut ov = OVERLAPPED {
                        hEvent: conn_evt,
                        ..Default::default()
                    };
                    let is_conn = match ConnectNamedPipe(pipe, Some(&mut ov)) {
                        Ok(()) => true,
                        Err(e) if e.code() == HRESULT::from_win32(535) => true, // ERROR_PIPE_CONNECTED
                        Err(e) if e.code() == HRESULT::from_win32(ERROR_IO_PENDING.0) => {
                            let handles = [conn_evt, stop_handle];
                            let wait = WaitForMultipleObjects(&handles, false, u32::MAX);
                            if wait == WAIT_OBJECT_0 {
                                let mut dummy = 0u32;
                                GetOverlappedResult(pipe, &ov, &mut dummy, false).is_ok()
                            } else {
                                let _ = CancelIoEx(pipe, Some(&ov));
                                let mut dummy = 0u32;
                                let _ = GetOverlappedResult(pipe, &ov, &mut dummy, true);
                                false
                            }
                        }
                        Err(_) => false,
                    };
                    let _ = CloseHandle(conn_evt);
                    is_conn
                };

                if connected && !PIPE_SERVER_STOP.load(Ordering::Acquire) {
                    let mut buf = vec![0u8; PIPE_BUF_BYTES as usize];
                    if let Some(bytes_read) =
                        unsafe { overlapped_read_message(pipe, &mut buf, PIPE_IO_TIMEOUT_MS) }
                    {
                        if bytes_read > 0 {
                            let slice = &buf[..bytes_read];
                            let ack = match serde_json::from_slice::<OpenFolderPipeRequest>(slice) {
                                Ok(req) if req.graceful_exit && !is_pipe_client_same_exe(pipe) => {
                                    OpenFolderPipeAck {
                                        ok: false,
                                        error: Some(
                                            "Unauthorized graceful_exit pipe client".to_string(),
                                        ),
                                    }
                                }
                                Ok(req) => match handler(req) {
                                    Ok(()) => OpenFolderPipeAck {
                                        ok: true,
                                        error: None,
                                    },
                                    Err(err) => OpenFolderPipeAck {
                                        ok: false,
                                        error: Some(err),
                                    },
                                },
                                Err(err) => OpenFolderPipeAck {
                                    ok: false,
                                    error: Some(format!("Invalid pipe payload: {err}")),
                                },
                            };
                            if let Ok(ack_bytes) = serde_json::to_vec(&ack) {
                                unsafe {
                                    let _ = overlapped_write_message(
                                        pipe,
                                        &ack_bytes,
                                        PIPE_IO_TIMEOUT_MS,
                                    );
                                }
                            }
                        }
                    }
                }
                unsafe {
                    let _ = DisconnectNamedPipe(pipe);
                    let _ = CloseHandle(pipe);
                }
            }
        });

    if spawn_res.is_err() {
        PIPE_STOP_EVENT.store(0, Ordering::SeqCst);
        PIPE_SERVER_RUNNING.store(false, Ordering::SeqCst);
        unsafe {
            let _ = CloseHandle(stop_evt);
        }
    }
}

/// Signals the open-folder pipe listener to stop cleanly and immediately wakes `ConnectNamedPipe`.
pub fn stop_open_folder_pipe_server() {
    PIPE_SERVER_STOP.store(true, Ordering::SeqCst);
    let raw = PIPE_STOP_EVENT.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(raw as *mut c_void));
        }
    }
}

/// Delivers an open-folder / select-file request to the already-running main PrismBar process
/// using bounded-timeout Overlapped I/O and verifies the server's structured `ok: true` ACK.
pub fn send_open_folder_to_running_prismbar(req: &OpenFolderPipeRequest) -> bool {
    let Ok(user_sid) = crate::elevated_helper::current_user_sid_string() else {
        return false;
    };
    let Ok(pipe_name) = build_open_folder_pipe_name(&user_sid) else {
        return false;
    };
    let pipe_w = wide(&pipe_name);
    let Ok(payload) = serde_json::to_vec(req) else {
        return false;
    };

    for attempt in 0..3 {
        let handle = unsafe {
            CreateFileW(
                PCWSTR(pipe_w.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(FILE_ATTRIBUTE_NORMAL.0 | FILE_FLAG_OVERLAPPED.0),
                HANDLE::default(),
            )
        };
        match handle {
            Ok(h) if !h.is_invalid() && h != INVALID_HANDLE_VALUE => {
                unsafe {
                    let mode = NAMED_PIPE_MODE(PIPE_READMODE_MESSAGE.0);
                    let _ = SetNamedPipeHandleState(h, Some(&mode), None, None);

                    if !req.graceful_exit {
                        let mut server_pid = 0u32;
                        if GetNamedPipeServerProcessId(h, &mut server_pid).is_ok()
                            && server_pid != 0
                        {
                            let _ = AllowSetForegroundWindow(server_pid);
                        }
                    }

                    let write_ok = overlapped_write_message(h, &payload, PIPE_IO_TIMEOUT_MS);
                    let mut ack_buf = [0u8; 512];
                    let ack_ok = if write_ok {
                        overlapped_read_message(h, &mut ack_buf, PIPE_IO_TIMEOUT_MS)
                            .filter(|&n| n > 0)
                            .and_then(|n| serde_json::from_slice::<OpenFolderPipeAck>(&ack_buf[..n]).ok())
                            .is_some_and(|ack| ack.ok)
                    } else {
                        false
                    };
                    let _ = CloseHandle(h);
                    return ack_ok;
                }
            }
            Err(_) => {
                let err = unsafe { GetLastError() };
                if err == ERROR_PIPE_BUSY && attempt < 2 {
                    unsafe {
                        let _ = WaitNamedPipeW(PCWSTR(pipe_w.as_ptr()), 400);
                    }
                    continue;
                }
                return false;
            }
            _ => return false,
        }
    }
    false
}

/// Requests a clean, graceful shutdown (native taskbar restore, helper teardown, Explorer
/// unregistration) from an already-running PrismBar instance of the exact same executable.
/// Returns `true` iff the running instance verified our executable path and acknowledged shutdown.
pub fn request_graceful_exit_running_prismbar() -> bool {
    send_open_folder_to_running_prismbar(&OpenFolderPipeRequest {
        graceful_exit: true,
        ..Default::default()
    })
}

// ======================= NATIVE EXPLORER FALLBACK & CONTROL PANEL GUARD =======================

fn launch_native_explorer_fallback(dir_or_shell: Option<&str>, select_file: Option<&str>) {
    let mut cmd = std::process::Command::new("explorer.exe");
    if let Some(file) = select_file.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.raw_arg(format!("/select,\"{file}\""));
    } else if let Some(dir) = dir_or_shell.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.raw_arg(format!("\"{dir}\""));
    }
    let _ = cmd.creation_flags(CREATE_NO_WINDOW).spawn();
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ParentProcessInfo {
    is_explorer: bool,
    is_plain_shell: bool,
}

fn is_plain_shell_exe_name(exe_name: &str) -> bool {
    let lower = exe_name.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "powershell.exe" | "pwsh.exe" | "cmd.exe")
}

fn inspect_parent_process() -> ParentProcessInfo {
    unsafe {
        let mut explorer_pid = 0u32;
        let shell_wnd = GetShellWindow();
        if !shell_wnd.0.is_null() {
            GetWindowThreadProcessId(shell_wnd, Some(&mut explorer_pid));
        }
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return ParentProcessInfo::default();
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let cur_pid = GetCurrentProcessId();
        let mut parent_pid = 0u32;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                if entry.th32ProcessID == cur_pid {
                    parent_pid = entry.th32ParentProcessID;
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let mut info = ParentProcessInfo {
            is_explorer: explorer_pid != 0 && parent_pid == explorer_pid,
            is_plain_shell: false,
        };
        if parent_pid != 0 && !info.is_explorer {
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    if entry.th32ProcessID == parent_pid {
                        let end = entry
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.szExeFile.len());
                        let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                        info.is_plain_shell = is_plain_shell_exe_name(&name);
                        break;
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = CloseHandle(snap);
        info
    }
}

/// Preserves in-place Windows Control Panel navigation when `explorer.exe` launches a subcategory
/// inside an already-open Control Panel window (exact `FilesLauncher.cpp` guard).
unsafe fn try_browse_existing_control_panel_window(folder_path: &str) -> bool {
    let cp_w = wide("::{26EE0668-A00A-44D7-9371-BEB064C98683}");
    let Ok(cp_item): Result<IShellItem, _> =
        SHCreateItemFromParsingName(PCWSTR(cp_w.as_ptr()), None)
    else {
        return false;
    };
    let Ok(cp_pidl) = SHGetIDListFromObject(&cp_item) else {
        return false;
    };

    let target_w = wide(folder_path);
    let target_pidl = match SHCreateItemFromParsingName::<_, _, IShellItem>(
        PCWSTR(target_w.as_ptr()),
        None,
    )
    .and_then(|item| SHGetIDListFromObject(&item))
    {
        Ok(p) => p,
        Err(_) => {
            CoTaskMemFree(Some(cp_pidl as *const c_void));
            return false;
        }
    };

    let mut opened = false;
    if let Ok(shell_windows) =
        CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_LOCAL_SERVER)
    {
        let count = shell_windows.Count().unwrap_or(0).clamp(0, 64);
        for idx in 0..count {
            let v = VARIANT::from(idx);
            let Ok(disp) = shell_windows.Item(&v) else {
                continue;
            };
            let Ok(serv) = disp.cast::<IServiceProvider>() else {
                continue;
            };
            let Ok(browser): Result<IShellBrowser, _> = serv.QueryService(&SID_STopLevelBrowser)
            else {
                continue;
            };
            let Ok(view) = browser.QueryActiveShellView() else {
                continue;
            };
            let Ok(folder_view) = view.cast::<IFolderView>() else {
                continue;
            };
            let Ok(folder): Result<IPersistFolder2, _> = folder_view.GetFolder() else {
                continue;
            };
            let Ok(cur_pidl) = folder.GetCurFolder() else {
                continue;
            };
            let is_cp = ILIsEqual(cur_pidl, cp_pidl).as_bool()
                || ILIsParent(cp_pidl, cur_pidl, false).as_bool();
            CoTaskMemFree(Some(cur_pidl as *const c_void));
            if is_cp
                && browser
                    .BrowseObject(target_pidl, SBSP_SAMEBROWSER | SBSP_ABSOLUTE)
                    .is_ok()
            {
                opened = true;
                break;
            }
        }
    }

    CoTaskMemFree(Some(target_pidl as *const c_void));
    CoTaskMemFree(Some(cp_pidl as *const c_void));
    opened
}

// ======================= COM OpenInFolder (IShellWindows RECEIVER) =======================

struct OpenInFolderShared {
    hwnd: AtomicIsize,
    folder_pidl: Mutex<usize>, // owns primary PIDLIST_ABSOLUTE freed on Drop
    selected_items: Mutex<Vec<String>>,
    shell_windows: Mutex<Option<IShellWindows>>,
    window_cookies: Mutex<Vec<i32>>,
}

impl Drop for OpenInFolderShared {
    fn drop(&mut self) {
        self.revoke_shell_window();
        if let Ok(mut slot) = self.folder_pidl.lock() {
            let ptr = *slot;
            *slot = 0;
            if ptr != 0 {
                unsafe {
                    CoTaskMemFree(Some(ptr as *const c_void));
                }
            }
        }
    }
}

/// Collects all distinct Win32 namespace PIDL aliases for `normalized_folder`, deduplicated via
/// `ILIsEqual`:
/// 1. `SHGetDesktopFolder().ParseDisplayName` (`MyComputer` PIDL — Electron/Chrome)
/// 2. `SHParseDisplayName` (Known-Folder PIDL — Desktop/Downloads/Documents/UserProfile & subfolders)
/// 3. `SHGetKnownFolderIDList(FOLDERID_Desktop)` when `normalized_folder` matches Desktop
///
/// Caller owns every returned `*mut ITEMIDLIST` and must free each with `CoTaskMemFree`.
unsafe fn collect_distinct_folder_pidl_aliases(normalized_folder: &str) -> Vec<*mut ITEMIDLIST> {
    let mut pidls: Vec<*mut ITEMIDLIST> = Vec::with_capacity(3);
    let mut push_unique = |cand: *mut ITEMIDLIST| {
        if cand.is_null() {
            return;
        }
        if ILGetSize(Some(cand as *const ITEMIDLIST)) == 0 {
            CoTaskMemFree(Some(cand as *const c_void));
            return;
        }
        let dup = pidls
            .iter()
            .any(|&existing| ILIsEqual(existing as *const _, cand as *const _).as_bool());
        if dup {
            CoTaskMemFree(Some(cand as *const c_void));
        } else {
            pidls.push(cand);
        }
    };

    let path_w = wide(normalized_folder);

    // (a) IShellFolder::ParseDisplayName on Desktop folder
    if let Ok(desktop) = SHGetDesktopFolder() {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if desktop
            .ParseDisplayName(
                HWND::default(),
                None,
                PCWSTR(path_w.as_ptr()),
                None,
                &mut pidl,
                std::ptr::null_mut(),
            )
            .is_ok()
        {
            push_unique(pidl);
        }
    }

    // (b) SHParseDisplayName (Known-Folder namespace alias)
    {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(path_w.as_ptr()), None, &mut pidl, 0, None).is_ok() {
            push_unique(pidl);
        }
    }

    // (c) FOLDERID_Desktop root PIDL when normalized_folder matches the user's Desktop path
    if let Ok(desk_pwstr) = SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), HANDLE::default()) {
        let desk_matches = desk_pwstr
            .to_string()
            .ok()
            .is_some_and(|s| normalize_folder_for_pidl(&s).eq_ignore_ascii_case(normalized_folder));
        CoTaskMemFree(Some(desk_pwstr.0 as *const c_void));
        if desk_matches {
            if let Ok(desk_pidl) =
                SHGetKnownFolderIDList(&FOLDERID_Desktop, 0, HANDLE::default())
            {
                push_unique(desk_pidl);
            }
        }
    }

    pidls
}

impl OpenInFolderShared {
    fn new() -> Self {
        let sw = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok() };
        Self {
            hwnd: AtomicIsize::new(0),
            folder_pidl: Mutex::new(0),
            selected_items: Mutex::new(Vec::new()),
            shell_windows: Mutex::new(sw),
            window_cookies: Mutex::new(Vec::new()),
        }
    }

    fn set_hwnd(&self, hwnd: HWND) {
        self.hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd.load(Ordering::Acquire) as *mut c_void)
    }

    fn take_selected_items(&self) -> Vec<String> {
        self.selected_items
            .lock()
            .ok()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default()
    }

    fn record_selected_item(&self, path: String) {
        if let Ok(mut g) = self.selected_items.lock() {
            if !g.iter().any(|existing| existing.eq_ignore_ascii_case(&path)) {
                g.push(path);
            }
        }
        let hwnd = self.hwnd();
        if !hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_ARM_SETTLE, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn revoke_shell_window(&self) {
        let cookies = self
            .window_cookies
            .lock()
            .ok()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        if cookies.is_empty() {
            return;
        }
        let sw_opt = self.shell_windows.lock().ok().and_then(|g| g.clone());
        let Some(sw) = sw_opt else {
            return;
        };
        for cookie in cookies {
            unsafe {
                let _ = sw.Revoke(cookie);
            }
        }
    }

    unsafe fn register_for_folder(&self, folder_path: &str, dispatch: &IDispatch) -> bool {
        let normalized_folder = normalize_folder_for_pidl(folder_path);
        let pidls = collect_distinct_folder_pidl_aliases(&normalized_folder);
        if pidls.is_empty() {
            return false;
        }

        // Own the first PIDL in `folder_pidl` for `IShellView::SelectItem` relative child combination,
        // and serialize every distinct alias PIDL into a `VARIANT` SAFEARRAY before freeing extras.
        let primary_pidl = pidls[0];
        let mut variants: Vec<VARIANT> = Vec::with_capacity(pidls.len());
        for &p in &pidls {
            let sz = ILGetSize(Some(p as *const ITEMIDLIST));
            if sz > 0 {
                if let Ok(v) = InitVariantFromBuffer(p as *const c_void, sz) {
                    variants.push(v);
                }
            }
        }
        for &extra in pidls.iter().skip(1) {
            CoTaskMemFree(Some(extra as *const c_void));
        }

        if let Ok(mut slot) = self.folder_pidl.lock() {
            if *slot != 0 {
                CoTaskMemFree(Some(*slot as *const c_void));
            }
            *slot = primary_pidl as usize;
        } else {
            CoTaskMemFree(Some(primary_pidl as *const c_void));
            return false;
        }

        if variants.is_empty() {
            return false;
        }
        let sw_opt = self.shell_windows.lock().ok().and_then(|g| g.clone());
        let Some(sw) = sw_opt else {
            return false;
        };

        // Revoke any stale cookies from an earlier registration before registering fresh aliases.
        self.revoke_shell_window();

        let hwnd_i32 = self.hwnd().0 as isize as i32;
        let mut cookies: Vec<i32> = Vec::with_capacity(variants.len());
        for pidl_var in &variants {
            if let Ok(cookie) = sw.Register(dispatch, hwnd_i32, SWC_BROWSER) {
                let _ = sw.OnNavigate(cookie, pidl_var);
                cookies.push(cookie);
            }
        }
        if cookies.is_empty() {
            return false;
        }
        if let Ok(mut guard) = self.window_cookies.lock() {
            *guard = cookies;
        }

        // Emit ONE post-navigation `DISPID_WINDOWREGISTERED (200)` pulse AFTER all `OnNavigate`
        // calls finish (with zero racy `RegisterPending` cookies!) so any `shell32!OpenFolderWindow`
        // that woke during the first `Register` immediately re-runs `FindWindowSW` and hits `S_OK`.
        if let Ok(pulse_cookie) = sw.Register(dispatch, hwnd_i32, SWC_BROWSER) {
            let _ = sw.Revoke(pulse_cookie);
        }
        true
    }
}

/// Companion `IShellBrowser` delegator returned when `QueryService(SID_STopLevelBrowser, IID_IShellBrowser)`
/// is requested, avoiding diamond `IOleWindow` inheritance while supporting both `IShellView` and
/// `IShellBrowser::QueryActiveShellView -> IShellView::SelectItem` callers.
#[implement(IShellBrowser)]
struct OpenInFolderBrowser {
    shared: Arc<OpenInFolderShared>,
    view: IShellView,
}

impl IOleWindow_Impl for OpenInFolderBrowser_Impl {
    fn GetWindow(&self) -> windows::core::Result<HWND> {
        let hwnd = self.shared.hwnd();
        if hwnd.0.is_null() {
            Err(E_FAIL.into())
        } else {
            Ok(hwnd)
        }
    }

    fn ContextSensitiveHelp(&self, _fentermode: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IShellBrowser_Impl for OpenInFolderBrowser_Impl {
    fn InsertMenusSB(
        &self,
        _hmenushared: HMENU,
        _lpmenuwidths: *mut OLEMENUGROUPWIDTHS,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetMenuSB(
        &self,
        _hmenushared: HMENU,
        _holemenures: isize,
        _hwndactiveobject: HWND,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn RemoveMenusSB(&self, _hmenushared: HMENU) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetStatusTextSB(&self, _pszstatustext: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn EnableModelessSB(&self, _fenable: BOOL) -> windows::core::Result<()> {
        Ok(())
    }

    fn TranslateAcceleratorSB(&self, _pmsg: *const MSG, _wid: u16) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn BrowseObject(&self, _pidl: *const ITEMIDLIST, _wflags: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetViewStateStream(&self, _grfmode: u32) -> windows::core::Result<IStream> {
        Err(E_NOTIMPL.into())
    }

    fn GetControlWindow(&self, _id: u32) -> windows::core::Result<HWND> {
        Err(E_NOTIMPL.into())
    }

    fn SendControlMsg(
        &self,
        _id: u32,
        _umsg: u32,
        _wparam: WPARAM,
        _lparam: LPARAM,
        _pret: *mut LRESULT,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryActiveShellView(&self) -> windows::core::Result<IShellView> {
        Ok(self.view.clone())
    }

    fn OnViewWindowActive(&self, _pshv: Option<&IShellView>) -> windows::core::Result<()> {
        Ok(())
    }

    fn SetToolbarItems(
        &self,
        _lpbuttons: *const TBBUTTON,
        _nbuttons: u32,
        _uflags: u32,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

/// Core `IShellWindows` receiver COM object implementing `IWebBrowserApp`, `IServiceProvider`,
/// and `IShellView` (matching `files-community/Files`'s proven `OpenInFolder` design) to capture
/// exact item PIDLs from `SHOpenFolderAndSelectItems` with ZERO native Windows Explorer window.
#[implement(IWebBrowserApp, IServiceProvider, IShellView)]
struct OpenInFolderReceiver {
    shared: Arc<OpenInFolderShared>,
}

impl OpenInFolderReceiver_Impl {
    fn as_dispatch(&self) -> windows::core::Result<IDispatch> {
        let wb: IWebBrowserApp = self.to_interface();
        wb.cast::<IDispatch>()
    }
}

impl IDispatch_Impl for OpenInFolderReceiver_Impl {
    fn GetTypeInfoCount(&self) -> windows::core::Result<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _itinfo: u32, _lcid: u32) -> windows::core::Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }

    fn GetIDsOfNames(
        &self,
        _riid: *const GUID,
        _rgsznames: *const PCWSTR,
        _cnames: u32,
        _lcid: u32,
        _rgdispid: *mut i32,
    ) -> windows::core::Result<()> {
        Err(DISP_E_UNKNOWNNAME.into())
    }

    fn Invoke(
        &self,
        _dispidmember: i32,
        _riid: *const GUID,
        _lcid: u32,
        _wflags: DISPATCH_FLAGS,
        _pdispparams: *const DISPPARAMS,
        _pvarresult: *mut VARIANT,
        _pexcepinfo: *mut EXCEPINFO,
        _puargerr: *mut u32,
    ) -> windows::core::Result<()> {
        Err(DISP_E_MEMBERNOTFOUND.into())
    }
}

impl IWebBrowser_Impl for OpenInFolderReceiver_Impl {
    fn GoBack(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GoForward(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GoHome(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GoSearch(&self) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Navigate(
        &self,
        _url: &BSTR,
        _flags: *const VARIANT,
        _targetframename: *const VARIANT,
        _postdata: *const VARIANT,
        _headers: *const VARIANT,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Refresh(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn Refresh2(&self, _level: *const VARIANT) -> windows::core::Result<()> {
        Ok(())
    }
    fn Stop(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn Application(&self) -> windows::core::Result<IDispatch> {
        self.as_dispatch()
    }
    fn Parent(&self) -> windows::core::Result<IDispatch> {
        self.as_dispatch()
    }
    fn Container(&self) -> windows::core::Result<IDispatch> {
        self.as_dispatch()
    }
    fn Document(&self) -> windows::core::Result<IDispatch> {
        self.as_dispatch()
    }
    fn TopLevelContainer(&self) -> windows::core::Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }
    fn Type(&self) -> windows::core::Result<BSTR> {
        Ok(BSTR::from("PrismBar"))
    }
    fn Left(&self) -> windows::core::Result<i32> {
        Ok(0)
    }
    fn SetLeft(&self, _left: i32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Top(&self) -> windows::core::Result<i32> {
        Ok(0)
    }
    fn SetTop(&self, _top: i32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Width(&self) -> windows::core::Result<i32> {
        Ok(0)
    }
    fn SetWidth(&self, _width: i32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Height(&self) -> windows::core::Result<i32> {
        Ok(0)
    }
    fn SetHeight(&self, _height: i32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn LocationName(&self) -> windows::core::Result<BSTR> {
        Ok(BSTR::new())
    }
    fn LocationURL(&self) -> windows::core::Result<BSTR> {
        Ok(BSTR::new())
    }
    fn Busy(&self) -> windows::core::Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
}

impl IWebBrowserApp_Impl for OpenInFolderReceiver_Impl {
    fn Quit(&self) -> windows::core::Result<()> {
        let hwnd = self.shared.hwnd();
        if !hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        Ok(())
    }

    fn ClientToWindow(&self, pcx: *mut i32, pcy: *mut i32) -> windows::core::Result<()> {
        if pcx.is_null() || pcy.is_null() {
            Err(E_POINTER.into())
        } else {
            Ok(())
        }
    }

    fn PutProperty(&self, _property: &BSTR, _vtvalue: &VARIANT) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetProperty(&self, _property: &BSTR) -> windows::core::Result<VARIANT> {
        Err(E_NOTIMPL.into())
    }

    fn Name(&self) -> windows::core::Result<BSTR> {
        Ok(BSTR::from("PrismBar"))
    }

    fn HWND(&self) -> windows::core::Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.shared.hwnd().0 as isize))
    }

    fn FullName(&self) -> windows::core::Result<BSTR> {
        let mut buf = [0u16; 512];
        let len = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
        if len == 0 {
            return Err(E_FAIL.into());
        }
        Ok(BSTR::from_wide(&buf[..len])?)
    }

    fn Path(&self) -> windows::core::Result<BSTR> {
        self.FullName()
    }

    fn Visible(&self) -> windows::core::Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetVisible(&self, _value: VARIANT_BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn StatusBar(&self) -> windows::core::Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetStatusBar(&self, _value: VARIANT_BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn StatusText(&self) -> windows::core::Result<BSTR> {
        Ok(BSTR::new())
    }

    fn SetStatusText(&self, _statustext: &BSTR) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn ToolBar(&self) -> windows::core::Result<i32> {
        Ok(0)
    }

    fn SetToolBar(&self, _value: i32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn MenuBar(&self) -> windows::core::Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetMenuBar(&self, _value: VARIANT_BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn FullScreen(&self) -> windows::core::Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetFullScreen(&self, _bfullscreen: VARIANT_BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IServiceProvider_Impl for OpenInFolderReceiver_Impl {
    fn QueryService(
        &self,
        _guidservice: *const GUID,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if ppvobject.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *ppvobject = std::ptr::null_mut();
            let requested = *riid;
            if requested == IShellBrowser::IID {
                let view: IShellView = self.to_interface();
                let browser: IShellBrowser = OpenInFolderBrowser {
                    shared: Arc::clone(&self.shared),
                    view,
                }
                .into();
                *ppvobject = browser.into_raw();
                return Ok(());
            }
            if requested == IShellView::IID || requested == IOleWindow::IID {
                let view: IShellView = self.to_interface();
                *ppvobject = view.into_raw();
                return Ok(());
            }
            if requested == IWebBrowserApp::IID
                || requested == IWebBrowser::IID
                || requested == IDispatch::IID
            {
                let wb: IWebBrowserApp = self.to_interface();
                *ppvobject = wb.into_raw();
                return Ok(());
            }
            if requested == IServiceProvider::IID {
                let sp: IServiceProvider = self.to_interface();
                *ppvobject = sp.into_raw();
                return Ok(());
            }
            if requested == IUnknown::IID {
                let unk: IUnknown = self.to_interface();
                *ppvobject = unk.into_raw();
                return Ok(());
            }
        }
        Err(E_NOINTERFACE.into())
    }
}

impl IOleWindow_Impl for OpenInFolderReceiver_Impl {
    fn GetWindow(&self) -> windows::core::Result<HWND> {
        let hwnd = self.shared.hwnd();
        if hwnd.0.is_null() {
            Err(E_FAIL.into())
        } else {
            Ok(hwnd)
        }
    }

    fn ContextSensitiveHelp(&self, _fentermode: BOOL) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IShellView_Impl for OpenInFolderReceiver_Impl {
    fn TranslateAccelerator(&self, _pmsg: *const MSG) -> HRESULT {
        E_NOTIMPL
    }

    fn EnableModeless(&self, _fenable: BOOL) -> windows::core::Result<()> {
        Ok(())
    }

    fn UIActivate(&self, _ustate: u32) -> windows::core::Result<()> {
        Ok(())
    }

    fn Refresh(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn CreateViewWindow(
        &self,
        _psvprevious: Option<&IShellView>,
        _pfs: *const FOLDERSETTINGS,
        _psb: Option<&IShellBrowser>,
        _prcview: *const RECT,
    ) -> windows::core::Result<HWND> {
        Err(E_NOTIMPL.into())
    }

    fn DestroyViewWindow(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn GetCurrentInfo(&self) -> windows::core::Result<FOLDERSETTINGS> {
        Ok(FOLDERSETTINGS::default())
    }

    fn AddPropertySheetPages(
        &self,
        _dwreserved: u32,
        _pfn: LPFNSVADDPROPSHEETPAGE,
        _lparam: LPARAM,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SaveViewState(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn SelectItem(&self, pidlitem: *const ITEMIDLIST, uflags: u32) -> windows::core::Result<()> {
        let interesting = (SVSI_SELECT.0 | SVSI_FOCUSED.0 | SVSI_ENSUREVISIBLE.0 | SVSI_EDIT.0) as u32;
        if pidlitem.is_null() || (uflags & interesting) == 0 {
            return Ok(());
        }
        let folder_ptr = self
            .shared
            .folder_pidl
            .lock()
            .map(|g| *g)
            .unwrap_or(0);
        if folder_ptr == 0 {
            return Err(E_UNEXPECTED.into());
        }
        unsafe {
            // Support both relative child PIDLs (Chrome/Electron) and full absolute PIDLs
            // (Firefox/Zen `nsLocalFile::RevealFile` passes `ILCreateFromPathW(file)` directly).
            let child_pidl = ILFindLastID(pidlitem);
            let mut resolved_path: Option<String> = None;
            if !child_pidl.is_null() {
                let abs_pidl = ILCombine(
                    Some(folder_ptr as *const ITEMIDLIST),
                    Some(child_pidl),
                );
                if !abs_pidl.is_null() {
                    if let Ok(item) = SHCreateItemFromIDList::<IShellItem>(abs_pidl) {
                        if let Ok(name_pwstr) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
                            if let Ok(path_str) = name_pwstr.to_string() {
                                let trimmed = path_str.trim();
                                if !trimmed.is_empty() {
                                    resolved_path = Some(trimmed.to_string());
                                }
                            }
                            CoTaskMemFree(Some(name_pwstr.0 as *const c_void));
                        }
                    }
                    CoTaskMemFree(Some(abs_pidl as *const c_void));
                }
            }
            if resolved_path.is_none() {
                if let Ok(item) = SHCreateItemFromIDList::<IShellItem>(pidlitem) {
                    if let Ok(name_pwstr) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) {
                        if let Ok(path_str) = name_pwstr.to_string() {
                            let trimmed = path_str.trim();
                            if !trimmed.is_empty() {
                                resolved_path = Some(trimmed.to_string());
                            }
                        }
                        CoTaskMemFree(Some(name_pwstr.0 as *const c_void));
                    }
                }
            }
            if let Some(p) = resolved_path {
                self.shared.record_selected_item(p);
            }
        }
        Ok(())
    }

    fn GetItemObject(
        &self,
        _uitem: &_SVGIO,
        _riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if !ppv.is_null() {
            unsafe {
                *ppv = std::ptr::null_mut();
            }
        }
        Err(E_NOINTERFACE.into())
    }
}

struct ReceiverWindowCtx {
    shared: Arc<OpenInFolderShared>,
    dispatch: IDispatch,
    folder_path: String,
    initial_timer_expired: Cell<bool>,
    _keep_alive: RefCell<Option<IWebBrowserApp>>,
}

unsafe extern "system" fn open_folder_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCREATE => {
            let cs = lparam.0 as *const CREATESTRUCTW;
            if cs.is_null() || (*cs).lpCreateParams.is_null() {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            let ctx_ptr = (*cs).lpCreateParams as *const ReceiverWindowCtx;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ctx_ptr as isize);
            (*ctx_ptr).shared.set_hwnd(hwnd);
            let cloak = BOOL(1);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                &cloak as *const BOOL as *const c_void,
                std::mem::size_of::<BOOL>() as u32,
            );
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CREATE => {
            let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ReceiverWindowCtx;
            if !ctx_ptr.is_null() {
                let ctx = &*ctx_ptr;
                let _ = ctx
                    .shared
                    .register_for_folder(&ctx.folder_path, &ctx.dispatch);
            }
            LRESULT(0)
        }
        WM_APP_ARM_SETTLE => {
            let _ = SetTimer(hwnd, ID_TIMER_SETTLE, MULTI_SELECT_SETTLE_MS, None);
            LRESULT(0)
        }
        WM_TIMER => {
            let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ReceiverWindowCtx;
            if wparam.0 == ID_TIMER_SETTLE {
                let _ = KillTimer(hwnd, ID_TIMER_SETTLE);
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            if wparam.0 == ID_TIMER_INITIAL {
                let _ = KillTimer(hwnd, ID_TIMER_INITIAL);
                if !ctx_ptr.is_null() {
                    (*ctx_ptr).initial_timer_expired.set(true);
                }
                PostQuitMessage(0);
                return LRESULT(0);
            }
            if wparam.0 == ID_TIMER_GRACE {
                let _ = KillTimer(hwnd, ID_TIMER_GRACE);
                PostQuitMessage(0);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Runs the ultra-fast `--open-folder` subprocess entrypoint before WebView2 initializes.
/// Intercepts both plain folder opens (`ShellExecute`) and `SHOpenFolderAndSelectItems`
/// ("Show in folder" from Chrome, Zen Browser/Firefox, ChatGPT, T3 Code, VS Code, Discord)
/// with ZERO native Windows Explorer flash and exact file selection.
pub fn run_open_folder_cli_mode(target: Option<String>) -> i32 {
    let route = classify_open_folder_target(target.as_deref());
    match route {
        OpenFolderRoute::NativeExplorer(raw) => {
            launch_native_explorer_fallback(Some(&raw), None);
            return 0;
        }
        OpenFolderRoute::ObsidianVirtual(uri) => {
            let req = OpenFolderPipeRequest {
                path: uri,
                ..Default::default()
            };
            if !send_open_folder_to_running_prismbar(&req) {
                launch_native_explorer_fallback(target.as_deref(), None);
            }
            return 0;
        }
        OpenFolderRoute::FilesystemFolder(folder_path) => {
            run_filesystem_open_folder(&folder_path)
        }
    }
}

fn run_filesystem_open_folder(folder_path: &str) -> i32 {
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninit = com_hr == S_OK || com_hr == HRESULT(1); // S_OK or S_FALSE

    struct StaGuard(bool);
    impl Drop for StaGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }
    let _sta = StaGuard(should_uninit);

    // Preserve in-place Control Panel navigation if launched by explorer.exe
    let parent_info = inspect_parent_process();
    if parent_info.is_explorer && unsafe { try_browse_existing_control_panel_window(folder_path) } {
        return 0;
    }

    // If the passed target is already a file path rather than a directory, select it directly.
    if let Ok(meta) = std::fs::metadata(folder_path) {
        if meta.is_file() {
            let parent = Path::new(folder_path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| folder_path.to_string());
            let req = OpenFolderPipeRequest {
                path: parent,
                select_file: Some(folder_path.to_string()),
                select_files: vec![folder_path.to_string()],
                graceful_exit: false,
            };
            if !send_open_folder_to_running_prismbar(&req) {
                launch_native_explorer_fallback(None, Some(folder_path));
            }
            return 0;
        }
    }

    let shared = Arc::new(OpenInFolderShared::new());
    let receiver: IWebBrowserApp = OpenInFolderReceiver {
        shared: Arc::clone(&shared),
    }
    .into();
    let Ok(dispatch) = receiver.cast::<IDispatch>() else {
        let req = OpenFolderPipeRequest {
            path: folder_path.to_string(),
            ..Default::default()
        };
        if !send_open_folder_to_running_prismbar(&req) {
            launch_native_explorer_fallback(Some(folder_path), None);
        }
        return 0;
    };

    let ctx = Box::new(ReceiverWindowCtx {
        shared: Arc::clone(&shared),
        dispatch,
        folder_path: folder_path.to_string(),
        initial_timer_expired: Cell::new(false),
        _keep_alive: RefCell::new(Some(receiver)),
    });

    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let cls_w = wide(OPEN_FOLDER_CLASS_NAME);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(open_folder_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(cls_w.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let title_w = wide("PrismBar OpenFolder");
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            HWND::default(),
            HMENU::default(),
            hinstance,
            Some(&*ctx as *const ReceiverWindowCtx as *const c_void),
        ) else {
            let req = OpenFolderPipeRequest {
                path: folder_path.to_string(),
                ..Default::default()
            };
            if !send_open_folder_to_running_prismbar(&req) {
                launch_native_explorer_fallback(Some(folder_path), None);
            }
            return 0;
        };

        // Always pump the STA message loop for `INITIAL_SELECT_WAIT_MS` before sending the
        // fallback open-folder pipe so incoming COM `SelectItem` RPCs from `SHOpenFolderAndSelectItems`
        // (Chrome, Zen, Telegram, or even PowerShell scripts) are serviced immediately without
        // stalling behind synchronous Named Pipe I/O.
        let _ = parent_info.is_plain_shell;
        let _ = SetTimer(hwnd, ID_TIMER_INITIAL, INITIAL_SELECT_WAIT_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let selected_items = shared.take_selected_items();
        if let Some(first_selected) = selected_items.first().cloned() {
            shared.revoke_shell_window();
            if IsWindow(hwnd).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
            let req = OpenFolderPipeRequest {
                path: folder_path.to_string(),
                select_file: Some(first_selected.clone()),
                select_files: selected_items,
                graceful_exit: false,
            };
            if !send_open_folder_to_running_prismbar(&req) {
                launch_native_explorer_fallback(None, Some(&first_selected));
            }
            return 0;
        }

        // No `SelectItem` within initial 160ms window: open the folder in Obsidian Explorer right
        // away, while continuing to pump `IShellWindows` briefly in case a slow
        // `SHOpenFolderAndSelectItems` caller delivers its selection late!
        let delivered = send_open_folder_to_running_prismbar(&OpenFolderPipeRequest {
            path: folder_path.to_string(),
            ..Default::default()
        });
        if !delivered {
            shared.revoke_shell_window();
            if IsWindow(hwnd).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
            launch_native_explorer_fallback(Some(folder_path), None);
            return 0;
        }

        if IsWindow(hwnd).as_bool() && ctx.initial_timer_expired.get() {
            let _ = SetTimer(hwnd, ID_TIMER_GRACE, LATE_SELECT_GRACE_MS, None);
            let mut grace_msg = MSG::default();
            while GetMessageW(&mut grace_msg, HWND::default(), 0, 0).0 > 0 {
                let _ = TranslateMessage(&grace_msg);
                DispatchMessageW(&grace_msg);
            }
            let late_items = shared.take_selected_items();
            if let Some(late_first) = late_items.first().cloned() {
                let _ = send_open_folder_to_running_prismbar(&OpenFolderPipeRequest {
                    path: folder_path.to_string(),
                    select_file: Some(late_first),
                    select_files: late_items,
                    graceful_exit: false,
                });
            }
        }

        shared.revoke_shell_window();
        if IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }

    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_folder_and_unregister_cli_flags() {
        let none = vec!["prismbar.exe".to_string()];
        assert_eq!(parse_open_folder_cli_args(&none), OpenFolderCli::NotOpenFolder);

        let bare = vec!["prismbar.exe".to_string(), "--open-folder".to_string()];
        assert_eq!(
            parse_open_folder_cli_args(&bare),
            OpenFolderCli::OpenFolder { target: None }
        );

        let with_path = vec![
            "prismbar.exe".to_string(),
            "--open-folder".to_string(),
            r"C:\Users\loki2\Downloads".to_string(),
        ];
        assert_eq!(
            parse_open_folder_cli_args(&with_path),
            OpenFolderCli::OpenFolder {
                target: Some(r"C:\Users\loki2\Downloads".to_string())
            }
        );

        let drive_quote = vec![
            "prismbar.exe".to_string(),
            "--open-folder".to_string(),
            "C:\"".to_string(),
        ];
        assert_eq!(
            parse_open_folder_cli_args(&drive_quote),
            OpenFolderCli::OpenFolder {
                target: Some(r"C:\".to_string())
            }
        );

        let unreg = vec![
            "prismbar.exe".to_string(),
            "--unregister-default-explorer".to_string(),
        ];
        assert_eq!(
            parse_open_folder_cli_args(&unreg),
            OpenFolderCli::UnregisterDefaultExplorer
        );
    }

    #[test]
    fn routes_virtual_control_panel_and_filesystem_paths_safely() {
        assert_eq!(
            classify_open_folder_target(None),
            OpenFolderRoute::ObsidianVirtual("explorer://newtab".to_string())
        );
        assert_eq!(
            classify_open_folder_target(Some("::{645FF040-5081-101B-9F08-00AA002F954E}")),
            OpenFolderRoute::ObsidianVirtual("explorer://trash".to_string())
        );
        assert_eq!(
            classify_open_folder_target(Some("shell:MyComputerFolder")),
            OpenFolderRoute::ObsidianVirtual("explorer://newtab".to_string())
        );
        assert_eq!(
            classify_open_folder_target(Some("::{26EE0668-A00A-44D7-9371-BEB064C98683}")),
            OpenFolderRoute::NativeExplorer("::{26EE0668-A00A-44D7-9371-BEB064C98683}".to_string())
        );
        assert_eq!(
            classify_open_folder_target(Some(r"C:\Users\loki2\Downloads")),
            OpenFolderRoute::FilesystemFolder(r"C:\Users\loki2\Downloads".to_string())
        );
    }

    #[test]
    fn identifies_plain_shell_launchers_for_zero_wait_dispatch() {
        assert!(is_plain_shell_exe_name("powershell.exe"));
        assert!(is_plain_shell_exe_name("POWERSHELL.EXE"));
        assert!(is_plain_shell_exe_name("pwsh.exe"));
        assert!(is_plain_shell_exe_name("cmd.exe"));
        assert!(!is_plain_shell_exe_name("chrome.exe"));
        assert!(!is_plain_shell_exe_name("zen.exe"));
        assert!(!is_plain_shell_exe_name("Telegram.exe"));
        assert!(!is_plain_shell_exe_name("explorer.exe"));
    }

    #[test]
    fn recognizes_only_prismbar_registry_commands() {
        assert!(is_prismbar_registry_command(
            r#""C:\Users\loki2\AppData\Local\PrismBar\prismbar.exe" --open-folder "%1""#
        ));
        assert!(!is_prismbar_registry_command(
            r#""C:\Program Files\Files\Files.App.Launcher.exe" "%1""#
        ));
        assert!(!is_prismbar_registry_command(r"C:\Windows\Explorer.exe"));
    }

    #[test]
    fn normalizes_folder_paths_for_canonical_pidl_matching() {
        assert_eq!(
            normalize_folder_for_pidl(r"C:\Users\loki2\Downloads\"),
            r"C:\Users\loki2\Downloads"
        );
        assert_eq!(normalize_folder_for_pidl(r"C:\"), r"C:\");
        assert_eq!(normalize_folder_for_pidl(r"D:/"), r"D:\");
        assert_eq!(normalize_folder_for_pidl(r"\\server\share\sub\"), r"\\server\share\sub");
    }

    #[test]
    fn hkcu_backup_and_restore_preserves_third_party_handler_and_cleans_temp_keys() {
        let pid = unsafe { GetCurrentProcessId() };
        let base = format!(r"Software\PrismBar\TestDefaultExplorer_{pid}");
        let target = format!(r"{base}\target\command");
        let backup = format!(r"{base}\backup");
        let foreign_cmd = r#""C:\Program Files\Files\Files.Launcher.exe" "%1""#;
        let prism_cmd = r#""C:\Users\loki2\AppData\Local\PrismBar\prismbar.exe" --open-folder "%1""#;

        write_hkcu_string_value(&target, None, foreign_cmd).expect("seed foreign cmd");
        write_hkcu_string_value(&target, Some("DelegateExecute"), "{FOREIGN-GUID}")
            .expect("seed foreign delegate");

        backup_hkcu_command_if_foreign(&backup, "slot", &target);
        write_hkcu_command_key(&target, prism_cmd).expect("write prismbar cmd");
        assert_eq!(read_hkcu_default_string(&target).as_deref(), Some(prism_cmd));

        assert!(restore_or_remove_hkcu_command(&backup, "slot", &target));
        assert_eq!(
            read_hkcu_default_string(&target).as_deref(),
            Some(foreign_cmd)
        );
        assert_eq!(
            read_hkcu_string_value(&target, Some("DelegateExecute")).as_deref(),
            Some("{FOREIGN-GUID}")
        );

        // A handler installed AFTER an earlier backup must replace the stale snapshot.
        let newer_cmd = r#""C:\Program Files\OtherManager\other.exe" "%1""#;
        backup_hkcu_command_if_foreign(&backup, "slot", &target);
        write_hkcu_command_key(&target, prism_cmd).expect("write prismbar cmd");
        write_hkcu_string_value(&target, None, newer_cmd).expect("another manager takes over");
        backup_hkcu_command_if_foreign(&backup, "slot", &target);
        write_hkcu_command_key(&target, prism_cmd).expect("prismbar takes back");
        assert!(restore_or_remove_hkcu_command(&backup, "slot", &target));
        assert_eq!(read_hkcu_default_string(&target).as_deref(), Some(newer_cmd));

        // Also verify Folder\shell & Directory\shell default verb backup/restore roundtrip
        let shell_key = format!(r"{base}\shell");
        backup_hkcu_shell_default(&backup, "folder_shell_default", &shell_key);
        write_hkcu_string_value(&shell_key, None, "open").expect("set shell default verb");
        assert_eq!(read_hkcu_default_string(&shell_key).as_deref(), Some("open"));
        assert!(restore_or_remove_hkcu_shell_default(
            &backup,
            "folder_shell_default",
            &shell_key
        ));
        assert_eq!(read_hkcu_default_string(&shell_key), None);

        // A verb chosen AFTER an earlier snapshot must win over the stale one.
        write_hkcu_string_value(&shell_key, None, "old_verb").expect("seed old verb");
        backup_hkcu_shell_default(&backup, "folder_shell_default", &shell_key);
        write_hkcu_string_value(&shell_key, None, "newer_verb").expect("newer verb");
        backup_hkcu_shell_default(&backup, "folder_shell_default", &shell_key);
        write_hkcu_string_value(&shell_key, None, "open").expect("prismbar takes back");
        assert!(restore_or_remove_hkcu_shell_default(
            &backup,
            "folder_shell_default",
            &shell_key
        ));
        assert_eq!(
            read_hkcu_default_string(&shell_key).as_deref(),
            Some("newer_verb")
        );
        delete_hkcu_value(&shell_key, None);

        // Verify Directory\shell default verb restores a pre-existing custom verb and preserves sibling subkeys
        let dir_shell_key = format!(r"{base}\dir_shell");
        let sibling_key = format!(r"{dir_shell_key}\WarpTab");
        write_hkcu_string_value(&dir_shell_key, None, "custom_verb").expect("seed dir default");
        write_hkcu_string_value(&sibling_key, None, "Open Warp").expect("seed sibling");
        backup_hkcu_shell_default(&backup, "directory_shell_default", &dir_shell_key);
        write_hkcu_string_value(&dir_shell_key, None, "open").expect("override dir default");
        assert_eq!(
            read_hkcu_default_string(&dir_shell_key).as_deref(),
            Some("open")
        );
        assert!(restore_or_remove_hkcu_shell_default(
            &backup,
            "directory_shell_default",
            &dir_shell_key
        ));
        assert_eq!(
            read_hkcu_default_string(&dir_shell_key).as_deref(),
            Some("custom_verb")
        );
        delete_hkcu_key_if_empty(&dir_shell_key);
        assert_eq!(
            read_hkcu_default_string(&sibling_key).as_deref(),
            Some("Open Warp")
        );

        // Clean up isolated test keys
        delete_hkcu_value(&sibling_key, None);
        delete_hkcu_key_if_empty(&sibling_key);
        delete_hkcu_value(&dir_shell_key, None);
        delete_hkcu_key_if_empty(&dir_shell_key);
        delete_hkcu_key_if_empty(&shell_key);
        delete_hkcu_value(&target, None);
        delete_hkcu_value(&target, Some("DelegateExecute"));
        delete_hkcu_key_if_empty(&target);
        delete_hkcu_key_if_empty(&format!(r"{base}\target"));
        delete_hkcu_key_if_empty(&backup);
        delete_hkcu_key_if_empty(&base);
    }

    #[test]
    fn clear_and_backup_folder_shell_default_leaves_unset_and_restores_foreign() {
        let pid = unsafe { GetCurrentProcessId() };
        let base = format!(r"Software\PrismBar\TestFolderShellClear_{pid}");
        let shell_key = format!(r"{base}\Folder\shell");
        let backup = format!(r"{base}\backup");

        // Case 1: Legacy PrismBar `"open"` default is cleared to `(value not set)`.
        write_hkcu_string_value(&shell_key, None, "open").expect("seed legacy open");
        clear_and_backup_hkcu_shell_default(&backup, "folder_shell_default", &shell_key);
        assert_eq!(read_hkcu_default_string(&shell_key), None);

        // Case 2: Foreign third-party default verb is backed up and cleared to `(value not set)`,
        // then cleanly restored on unregister even though current `(Default)` is unset!
        write_hkcu_string_value(&shell_key, None, "ThirdPartyOpen").expect("seed foreign verb");
        clear_and_backup_hkcu_shell_default(&backup, "folder_shell_default", &shell_key);
        assert_eq!(read_hkcu_default_string(&shell_key), None);
        assert!(restore_or_remove_hkcu_shell_default(
            &backup,
            "folder_shell_default",
            &shell_key
        ));
        assert_eq!(
            read_hkcu_default_string(&shell_key).as_deref(),
            Some("ThirdPartyOpen")
        );

        // Cleanup isolated test keys
        delete_hkcu_value(&shell_key, None);
        delete_hkcu_key_if_empty(&shell_key);
        delete_hkcu_key_if_empty(&format!(r"{base}\Folder"));
        delete_hkcu_key_if_empty(&backup);
        delete_hkcu_key_if_empty(&base);
    }

    #[test]
    fn collect_distinct_folder_pidl_aliases_deduplicates_and_includes_desktop_aliases() {
        let _com = crate::windows_tracker::ComGuard::init_sta();
        let desk_path = unsafe {
            SHGetKnownFolderPath(&FOLDERID_Desktop, KNOWN_FOLDER_FLAG(0), HANDLE::default())
                .ok()
                .map(|pw| {
                    let s = pw.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(pw.0 as *const c_void));
                    normalize_folder_for_pidl(&s)
                })
        };
        if let Some(desktop) = desk_path.filter(|s| !s.is_empty()) {
            let pidls = unsafe { collect_distinct_folder_pidl_aliases(&desktop) };
            assert!(
                !pidls.is_empty(),
                "Desktop must resolve at least one PIDL alias"
            );
            // Every returned PIDL must be strictly pairwise non-equal under ILIsEqual.
            for i in 0..pidls.len() {
                for j in (i + 1)..pidls.len() {
                    let eq = unsafe {
                        ILIsEqual(pidls[i] as *const _, pidls[j] as *const _).as_bool()
                    };
                    assert!(!eq, "duplicate PIDL alias at indices {i} and {j}");
                }
            }
            for p in pidls {
                unsafe {
                    CoTaskMemFree(Some(p as *const c_void));
                }
            }
        }
    }
}

fn normalize_folder_for_pidl(raw: &str) -> String {
    let trimmed = raw.trim().replace('/', "\\");
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        return format!("{trimmed}\\");
    }
    if trimmed.len() == 3 && trimmed.as_bytes()[1] == b':' && trimmed.ends_with('\\') {
        return trimmed;
    }
    let stripped = trimmed.trim_end_matches('\\');
    if stripped.len() == 2 && stripped.as_bytes()[1] == b':' {
        format!("{stripped}\\")
    } else if stripped.is_empty() {
        trimmed
    } else {
        stripped.to_string()
    }
}
