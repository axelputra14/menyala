// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use tauri::{AppHandle, Emitter, Manager};
use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::prelude::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use sha2::{Sha384, Digest};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_positioner::{WindowExt, Position};
use anyhow::{Result, Context};

use windows::{
    core::{w, HRESULT, PCWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        UI::{
            Shell::{ExtractIconExW, SHFILEINFOW, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
                SHGetImageList, SHIL_JUMBO, SHGetFileInfoW,
                ShellExecuteExW, SHELLEXECUTEINFOW, SEE_MASK_NOASYNC, SEE_MASK_FLAG_NO_UI},
            WindowsAndMessaging::{
                HICON, GetIconInfo, ICONINFO, SW_SHOWNORMAL, DestroyIcon,
                FindWindowW, GetWindow, GetWindowLongW, SetWindowLongPtrW, SetWindowPos,
                GWLP_HWNDPARENT, GWL_EXSTYLE, GW_HWNDPREV, GW_OWNER,
                HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
                WS_EX_TOPMOST,
            }
        },
        Storage::FileSystem::{
            MoveFileExW, ReplaceFileW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            REPLACE_FILE_FLAGS,
        },
        Graphics::Gdi::{
            DeleteObject, GetDC, ReleaseDC,
            GetObjectW, GetDIBits,
            BITMAP, BITMAPINFO, BITMAPINFOHEADER,
            DIB_RGB_COLORS,
            BI_RGB
        },
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
    }
};

use image::{RgbaImage, ImageEncoder};
use image::codecs::png::PngEncoder;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppEntry {
    /// Stable identity for the frontend; entries saved without one get one on load.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub exe: String,
    pub publisher: String,
    pub icon: Option<String>, // null in JSON → None in Rust
}

/// Window size while showing the dock; matches the window size in `tauri.conf.json`.
const DOCK_SIZE: (u32, u32) = (650, 210);
/// Window size while the app editor is open.
const EDITOR_SIZE: (u32, u32) = (1050, 1050);

static SAVE_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Turns an internal error into the plain string a Tauri command returns, keeping its context chain.
fn to_cmd_err(err: anyhow::Error) -> String {
    format!("{err:#}")
}

fn path_to_wide(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// The color and mask bitmaps behind an HICON, freed automatically when dropped.
struct IconBitmaps {
    info: ICONINFO,
    bitmap: BITMAP,
}

impl IconBitmaps {
    fn read(icon: HICON) -> Result<Self> {
        let mut info = ICONINFO::default();
        unsafe { GetIconInfo(icon, &mut info) }.context("GetIconInfo failed")?;
        // From here on Drop owns the two bitmaps, so every early return below frees them
        let mut bitmaps = Self { info, bitmap: BITMAP::default() };

        let read = unsafe {
            GetObjectW(
                bitmaps.info.hbmColor.into(),
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bitmaps.bitmap as *mut BITMAP as *mut std::ffi::c_void),
            )
        };
        if read == 0 {
            anyhow::bail!("GetObjectW failed");
        }
        Ok(bitmaps)
    }

    fn area(&self) -> i32 {
        self.bitmap.bmWidth * self.bitmap.bmHeight
    }
}

impl Drop for IconBitmaps {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.info.hbmColor.into());
            let _ = DeleteObject(self.info.hbmMask.into());
        }
    }
}

fn hicon_to_png_bytes(icon: HICON) -> Result<Vec<u8>> {
    let bitmaps = IconBitmaps::read(icon)?;
    let width = bitmaps.bitmap.bmWidth as u32;
    let height = bitmaps.bitmap.bmHeight as u32;

    unsafe {
        //
        // 1. Prepare BITMAPINFO for GetDIBits
        //
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = width as i32;
        bi.bmiHeader.biHeight = -(height as i32); // top-down
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0; // Cast to u32

        //
        // 2. Read the color bitmap as top-down BGRA
        //
        let mut bgra_data = vec![0u8; (width * height * 4) as usize];

        let hdc = GetDC(None);
        if hdc.0.is_null() {
            anyhow::bail!("GetDC failed");
        }

        let result = GetDIBits(
            hdc,
            bitmaps.info.hbmColor,
            0,
            height,
            Some(bgra_data.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );

        ReleaseDC(None, hdc);

        if result == 0 {
            anyhow::bail!("GetDIBits failed");
        }

        //
        // 3. BGRA → RGBA
        //
        for px in bgra_data.chunks_exact_mut(4) {
            px.swap(0, 2); // B ↔ R
        }

        //
        // 4. Encode PNG using PngEncoder (image 0.25+)
        //
        let img = RgbaImage::from_raw(width, height, bgra_data)
            .context("Failed to build RGBA image")?;

        let mut png_bytes = Vec::new();
        PngEncoder::new(&mut png_bytes).write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            image::ColorType::Rgba8.into(), // Convert to ExtendedColorType
        )?;

        Ok(png_bytes)
    }
}

fn extract_shell_hicon(path: &Path) -> Result<HICON> {
    unsafe {
        let _com = ComApartment::initialize()?;

        let wide = path_to_wide(path);

        // 1. Ask Shell for system icon index
        let mut info = SHFILEINFOW::default();

        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info as *mut SHFILEINFOW),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES,
        );

        if ok == 0 {
            anyhow::bail!("SHGetFileInfoW failed");
        }

        // 2. Get the Jumbo image list (256x256)
        let image_list = SHGetImageList::<windows::Win32::UI::Controls::IImageList>(SHIL_JUMBO as i32)
            .map_err(|_| anyhow::anyhow!("SHGetImageList failed"))?;

        // 3. Extract HICON from image list
        let hicon = image_list
            .GetIcon(info.iIcon, 0)
            .map_err(|_| anyhow::anyhow!("IImageList::GetIcon failed"))?;

        if hicon.0.is_null() {
            anyhow::bail!("Shell returned null HICON");
        }

        Ok(hicon)
    }
}

struct ComApartment;

impl ComApartment {
    fn initialize() -> Result<Self> {
        unsafe {
            let result = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            if result.is_err() {
                return Err(anyhow::anyhow!("CoInitializeEx failed: {result:?}"));
            }
        }

        Ok(Self)
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        unsafe {
            windows::Win32::System::Com::CoUninitialize();
        }
    }
}


fn extract_largest_hicon(path: &Path) -> Result<HICON> {
    let wide = path_to_wide(path);

    //
    // First call ExtractIconExW with count = 0 to get total icons
    //
    let total = unsafe {
        ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            0,
            None,
            None,
            0, // count = 0 means "just tell me how many icons exist"
        )
    };

    if total == 0 {
        anyhow::bail!("No icons found in exe");
    }

    //
    // Allocate buffers for all icons
    //
    let mut large_icons = vec![HICON::default(); total as usize];
    let mut small_icons = vec![HICON::default(); total as usize];

    //
    // Actually load the icons
    //
    let extracted = unsafe {
        ExtractIconExW(
            PCWSTR(wide.as_ptr()),
            0,
            Some(large_icons.as_mut_ptr()),
            Some(small_icons.as_mut_ptr()),
            total,
        )
    };

    if extracted == 0 {
        anyhow::bail!("ExtractIconExW failed to extract icons");
    }

    //
    // Pick the icon with the largest bitmap; on ties the first (large before small) wins
    //
    let all_icons = || large_icons.iter().chain(small_icons.iter()).copied();
    let best_icon = all_icons()
        .filter(|icon| !icon.0.is_null())
        .filter_map(|icon| IconBitmaps::read(icon).ok().map(|b| (icon, b.area())))
        .rev() // max_by_key keeps the last maximum, so walk backwards to keep the first
        .max_by_key(|&(_, area)| area)
        .map(|(icon, _)| icon);

    //
    // Destroy every icon handle we are not returning
    //
    for icon in all_icons() {
        if !icon.0.is_null() && Some(icon) != best_icon {
            unsafe { let _ = DestroyIcon(icon); }
        }
    }

    best_icon.context("Failed to find usable icon")
}

fn extract_largest_icon_png(path: &Path) -> Result<Vec<u8>> {
    // 1. Extract best icon handle
    let hicon = extract_shell_hicon(path)
        .or_else(|_| extract_largest_hicon(path))?;

    // 2. Convert HICON → PNG bytes
    let png_bytes = hicon_to_png_bytes(hicon)?;

    // 3. Destroy the icon handle (VERY IMPORTANT)
    unsafe {
        let _ = DestroyIcon(hicon);
    }

    Ok(png_bytes)
}

pub fn save_apps(json_path: &Path, apps: &[AppEntry]) -> Result<()> {
    let json = serde_json::to_string_pretty(apps)
        .context("Failed to serialize apps.json")?;

    let counter = SAVE_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = json_path.with_file_name(format!(
        "{}.{}.{}.tmp",
        json_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("apps.json"),
        std::process::id(),
        counter,
    ));

    let write_result = (|| -> anyhow::Result<()> {
        let mut temp_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .context("Failed to create temporary apps.json")?;

        temp_file
            .write_all(json.as_bytes())
            .context("Failed to write temporary apps.json")?;
        temp_file
            .sync_all()
            .context("Failed to flush temporary apps.json")?;
        drop(temp_file);

        let replacement = path_to_wide(json_path);
        let temporary = path_to_wide(&tmp_path);

        unsafe {
            if json_path.exists() {
                ReplaceFileW(
                    windows::core::PCWSTR(replacement.as_ptr()),
                    windows::core::PCWSTR(temporary.as_ptr()),
                    None,
                    REPLACE_FILE_FLAGS(0),
                    None,
                    None,
                )
                .context("Failed to replace apps.json")?;
            } else {
                MoveFileExW(
                    windows::core::PCWSTR(temporary.as_ptr()),
                    windows::core::PCWSTR(replacement.as_ptr()),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
                .context("Failed to move new apps.json into place")?;
            }
        }

        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }

    write_result
}

/// Load the working `apps.json`, giving any entry without an id a permanent one.
pub fn load_apps(json_path: &Path) -> Result<Vec<AppEntry>> {
    let data = fs::read_to_string(json_path)?;
    let mut apps: Vec<AppEntry> = serde_json::from_str(&data)?;

    let mut assigned = false;
    for entry in apps.iter_mut().filter(|entry| entry.id.is_empty()) {
        entry.id = uuid::Uuid::new_v4().to_string();
        assigned = true;
    }
    // Saved right away so every later load sees the same ids
    if assigned {
        save_apps(json_path, &apps)?;
    }
    Ok(apps)
}

fn refresh_apps_impl(app: &AppHandle) -> Result<Vec<AppEntry>> {
    let json_path = ensure_apps_json(app)?;
    let mut apps = load_apps(&json_path)?;
    let icocache_dir = ensure_icocache_dir(app)?;

    let mut changed = false;

    // Always re-resolve the icon: the cache key is cheap to compute and changes
    // whenever the exe path or the exe itself changes, so stale icons get replaced.
    for entry in apps.iter_mut() {
        let exe_path = Path::new(&entry.exe);
        let icon = if exe_path.exists() {
            match extract_icon_cached(exe_path, &icocache_dir) {
                Ok(icon_path) => Some(icon_path.to_string_lossy().into_owned()),
                Err(err) => {
                    eprintln!("Failed to extract icon for {}: {err:#}", entry.exe);
                    None
                }
            }
        } else {
            None
        };

        if entry.icon != icon {
            entry.icon = icon;
            changed = true;
        }
    }

    // Persist only if modified
    if changed {
        save_apps(&json_path, &apps)?;
    }
    Ok(apps)
}

#[tauri::command]
async fn refresh_apps(app: AppHandle) -> Result<Vec<AppEntry>, String> {
    // Icon extraction is blocking Win32 work; keep it off the main thread
    tauri::async_runtime::spawn_blocking(move || refresh_apps_impl(&app))
        .await
        .map_err(|e| e.to_string())?
        .map_err(to_cmd_err)
}

/// Shrinks the window back to the dock and returns it to the bottom of the screen.
#[tauri::command]
fn reset_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        // Resize first so BottomCenter is computed from the dock size
        let _ = win.set_size(tauri::Size::Physical(
            tauri::PhysicalSize::new(DOCK_SIZE.0, DOCK_SIZE.1)
        ));
        let _ = win.move_window(Position::BottomCenter);
    }
}

/// Cache key for an exe's icon: path + size + modified time.
/// Cheap to compute (metadata only) and changes whenever the exe is replaced or updated.
pub fn icon_cache_key(path: &Path) -> Result<String> {
    let metadata = fs::metadata(path)?;
    let modified = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    // Normalize for consistency (lowercase + absolute path)
    let normalized = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_lowercase();

    // Compute SHA-384 digest
    let mut hasher = Sha384::new();
    hasher.update(normalized.as_bytes());
    hasher.update(metadata.len().to_le_bytes());
    hasher.update(modified.to_le_bytes());

    // Convert to hex string
    Ok(hex::encode(hasher.finalize()))
}

pub fn ensure_icocache_dir(app: &AppHandle) -> Result<PathBuf> {
    // Base directory managed by Tauri (e.g., AppData\Roaming\<app>)
    let base_dir = app.path().app_config_dir()?;
    let cache_dir = base_dir.join("icocache");

    // Create it if missing
    fs::create_dir_all(&cache_dir)?;

    Ok(cache_dir)
}

#[tauri::command]
fn get_apps(app: AppHandle) -> Result<Vec<AppEntry>, String> {
    ensure_apps_json(&app)
        .and_then(|json_path| load_apps(&json_path))
        .map_err(to_cmd_err)
}

#[tauri::command]
fn update_apps(app: AppHandle, apps: Vec<AppEntry>) -> Result<(), String> {
    ensure_apps_json(&app)
        .and_then(|json_path| save_apps(&json_path, &apps))
        .map_err(to_cmd_err)
}

fn ensure_apps_json(app: &AppHandle) -> Result<PathBuf> {
    // 1. Find (or create) the user config dir
    let config_dir = app.path().app_config_dir()
        .map_err(|e| anyhow::anyhow!("failed to get app_config_dir: {e}"))?;
    fs::create_dir_all(&config_dir)
        .map_err(|e| anyhow::anyhow!("failed to create config_dir {config_dir:?}: {e}"))?;

    // Target path inside config dir
    let json_path = config_dir.join("apps.json");

    // 2. If user config doesn’t exist yet, seed it
    if !json_path.exists() {
        // Try bundled resource first
        let resource_path: PathBuf = match app.path().resolve("apps.json", tauri::path::BaseDirectory::Resource) {
            Ok(path) => path,
            Err(_) => PathBuf::from("src-tauri/resources/apps.json"), // fallback for dev
        };

        if resource_path.exists() {
            fs::copy(&resource_path, &json_path)
                .map_err(|e| anyhow::anyhow!("failed to copy from {resource_path:?} to {json_path:?}: {e}"))?;
            println!("Seeded apps.json from {:?}", resource_path);
        } else {
            // Last fallback: just create empty JSON
            fs::write(&json_path, "[]")?;
            println!("apps.json not found in resources, created empty file at {:?}", json_path);
        }
    }

    Ok(json_path)
}


/// `cache_dir` must already exist (see `ensure_icocache_dir`).
pub fn extract_icon_cached(
    exe_path: &Path,
    cache_dir: &Path,
) -> Result<PathBuf> {
    // 1. Compute the cache key
    let hash = icon_cache_key(exe_path)?;
    let file_name = format!("{hash}.png");

    let out_path = cache_dir.join(file_name);

    // 2. Cache hit → return immediately
    if out_path.exists() {
        return Ok(out_path);
    }

    // 3. Extract largest icon → PNG bytes
    let png_bytes = extract_largest_icon_png(exe_path)?;

    // 4. Write to disk
    fs::write(&out_path, png_bytes)?;

    Ok(out_path)
}

/// Launch through the Windows shell (like double-clicking in Explorer):
/// handles UAC elevation, .lnk shortcuts and .bat/.cmd scripts.
fn shell_launch(exe: &str) -> Result<(), String> {
    let _com = ComApartment::initialize().map_err(|e| e.to_string())?;

    let exe_path = Path::new(exe);
    let file = path_to_wide(exe_path);
    let dir = path_to_wide(exe_path.parent().unwrap_or_else(|| Path::new(".")));

    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| {
        // User dismissed the UAC prompt; not an error worth showing
        if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
            "cancelled".to_string()
        } else {
            e.message().to_string()
        }
    })
}

#[tauri::command]
async fn launch_app(exe: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || shell_launch(&exe))
        .await
        .map_err(|e| e.to_string())?
}

/// Brings the main window back from minimized/hidden and focuses it.
fn show_main(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    let window = app.get_webview_window("main")?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    Some(window)
}

/// Moves the dock directly above the desktop, wherever the desktop is in the stack.
/// Show Desktop raises Progman and restoring lowers it, but the dock doesn't follow it down.
unsafe fn place_above_desktop(dock: HWND, progman: HWND) {
    unsafe {
        let above_desktop = GetWindow(progman, GW_HWNDPREV).ok();
        if above_desktop == Some(dock) {
            return;
        }
        // Inserting behind a topmost window could make the dock topmost too
        let insert_after = above_desktop
            .filter(|window| GetWindowLongW(*window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0)
            .unwrap_or(HWND_TOP);
        let _ = SetWindowPos(dock, Some(insert_after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Makes the dock an owned window of the desktop (Progman). Windows keeps owned windows
/// above their owner, so the dock survives desktop clicks while normal windows still cover it.
fn attach_to_desktop(dock: HWND) -> bool {
    unsafe {
        let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null()) else {
            return false;
        };
        if !GetWindow(dock, GW_OWNER).is_ok_and(|owner| owner == progman) {
            SetWindowLongPtrW(dock, GWLP_HWNDPARENT, progman.0 as isize);
        }
        place_above_desktop(dock, progman);
        GetWindow(dock, GW_OWNER).is_ok_and(|owner| owner == progman)
    }
}

/// Pins the dock to the desktop, then keeps it there: re-attaches when Explorer restarts and
/// replaces Progman, and sinks the dock again after Show Desktop is undone.
fn pin_to_desktop(dock: isize) {
    if !attach_to_desktop(HWND(dock as *mut _)) {
        eprintln!("Failed to attach dock to desktop");
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        attach_to_desktop(HWND(dock as *mut _));
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_positioner::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.set_focus();
            }
        }))
        .setup(|app| {
            let open_i = MenuItem::with_id(app, "open", "Open AppData", true, None::<&str>)?;
            let refresh_i = MenuItem::with_id(app, "refresh", "Refresh Apps", true, None::<&str>)?;
            let edit_i = MenuItem::with_id(app, "edit", "Edit Apps", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open_i, &refresh_i, &edit_i, &quit_i])?;

            if let Some(win) = app.get_webview_window("main") {
                let _ = win.move_window(Position::BottomCenter);
                pin_to_desktop(win.hwnd()?.0 as isize);
            }

            let _tray = TrayIconBuilder::new()
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle());
                    }
                })
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => match app.path().app_config_dir() {
                        Ok(path) => {
                            let _ = app.opener().open_path(path.to_string_lossy(), None::<&str>);
                        }
                        Err(err) => eprintln!("Failed to get config dir: {err}"),
                    },
                    "refresh" => {
                        // Off the main thread like the refresh_apps command; push the result to the frontend
                        let app = app.clone();
                        tauri::async_runtime::spawn_blocking(move || match refresh_apps_impl(&app) {
                            Ok(apps) => {
                                let _ = app.emit("apps-updated", apps);
                            }
                            Err(err) => {
                                let err = to_cmd_err(err);
                                eprintln!("Failed to refresh apps: {err}");
                                let _ = app.emit("apps-refresh-failed", err);
                            }
                        });
                    }
                    "edit" => {
                        if let Some(window) = show_main(app) {
                            let _ = window.set_size(tauri::Size::Physical(
                                tauri::PhysicalSize::new(EDITOR_SIZE.0, EDITOR_SIZE.1)
                            ));
                            let _ = window.center();
                        }
                        let _ = app.emit("show-editor", ());
                    }
                    "quit" => app.exit(0),
                    other => eprintln!("menu item {other:?} not handled"),
                })
                .icon(app.default_window_icon().unwrap().clone())
                .build(app)?;

            ensure_apps_json(app.handle())?;
            ensure_icocache_dir(app.handle())?;

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_apps,
            refresh_apps,
            reset_window,
            launch_app,
            update_apps
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
