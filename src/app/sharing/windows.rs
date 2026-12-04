//! Native Windows Share UI integration using the application's `windows` 0.62.2
//! dependency. This intentionally mirrors the desktop WinRT contract rather than
//! pulling in `robius-share` and its separate `windows` 0.56 dependency.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use ::windows::{
    ApplicationModel::DataTransfer::{
        DataPackageOperation, DataRequest, DataRequestedEventArgs, DataTransferManager,
    },
    Foundation::{Collections::IIterable, TypedEventHandler},
    Storage::{IStorageItem, StorageFile},
    Win32::{
        Foundation::HWND,
        UI::{Shell::IDataTransferManagerInterop, WindowsAndMessaging::GetForegroundWindow},
    },
    core::{AgileReference, HSTRING, Interface, factory},
};

/// One outstanding DataRequested subscription per native window. A subsequent
/// share request removes the previous handler before registering a new one.
static ACTIVE_REGISTRATIONS: Mutex<BTreeMap<isize, i64>> = Mutex::new(BTreeMap::new());

pub(super) fn share_file(path: &Path, title: &str) -> Result<(), String> {
    if !DataTransferManager::IsSupported().map_err(|error| error.to_string())? {
        return Err("The Windows Share UI is not supported on this device.".to_owned());
    }

    // Resolve the WinRT storage item before opening Share UI. The DataRequested
    // handler must be synchronous and should not perform filesystem/async work.
    let storage_item = resolve_storage_item(path)?;

    // The Share command is invoked from the focused JPEG Viewer window.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0 == 0 {
        return Err("Could not find the JPEG Viewer window to own the Share UI.".to_owned());
    }

    remove_stale_registration(hwnd.0);

    let interop: IDataTransferManagerInterop =
        factory::<DataTransferManager, IDataTransferManagerInterop>()
            .map_err(|error| error.to_string())?;
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd) }
        .map_err(|error| error.to_string())?;

    let active_token = Arc::new(Mutex::new(None::<i64>));
    let handler_token = Arc::clone(&active_token);
    let handler_hwnd = hwnd.0;
    let handler_title = title.to_owned();
    let handler_storage_item = storage_item;

    let handler = TypedEventHandler::new(move |_sender, args| {
        let result = (|| -> ::windows::core::Result<()> {
            if let Some(args) = args.as_ref() {
                let request = args.Request()?;
                fill_request(&handler_title, &handler_storage_item, &request)?;
            }
            Ok(())
        })();

        remove_current_registration(handler_hwnd, handler_token.as_ref());
        result
    });

    let token = manager
        .DataRequested(&handler)
        .map_err(|error| error.to_string())?;
    if let Ok(mut active) = active_token.lock() {
        *active = Some(token);
    }
    record_registration(hwnd.0, token);

    if let Err(error) = unsafe { interop.ShowShareUIForWindow(hwnd) } {
        // If the UI did not open, DataRequested will never fire, so remove now.
        remove_current_registration(hwnd.0, active_token.as_ref());
        return Err(error.to_string());
    }

    Ok(())
}

fn resolve_storage_item(path: &Path) -> Result<AgileReference<IStorageItem>, String> {
    let canonical = std::fs::canonicalize(path).map_err(|error| error.to_string())?;
    let canonical = strip_verbatim_prefix(&canonical);
    let storage_file = StorageFile::GetFileFromPathAsync(&HSTRING::from(canonical.as_path()))
        .map_err(|error| error.to_string())?
        .get()
        .map_err(|error| error.to_string())?;
    let item: IStorageItem = storage_file
        .cast()
        .map_err(|error| error.to_string())?;
    AgileReference::new(&item).map_err(|error| error.to_string())
}

fn fill_request(
    title: &str,
    storage_item: &AgileReference<IStorageItem>,
    request: &DataRequest,
) -> ::windows::core::Result<()> {
    let data = request.Data()?;
    let properties = data.Properties()?;
    properties.SetTitle(&HSTRING::from(title))?;
    data.SetRequestedOperation(DataPackageOperation::Copy)?;

    // Resolve the agile item on the DataRequested callback's apartment and expose
    // it as a read-only attachment so share targets cannot modify the source file.
    let item = storage_item.resolve()?;
    let items = IIterable::<IStorageItem>::try_from(vec![Some(item)])?;
    data.SetStorageItemsReadOnly(&items)?;

    Ok(())
}

fn record_registration(hwnd: isize, token: i64) {
    if let Ok(mut registrations) = ACTIVE_REGISTRATIONS.lock() {
        registrations.insert(hwnd, token);
    }
}

fn forget_registration(hwnd: isize, token: i64) {
    if let Ok(mut registrations) = ACTIVE_REGISTRATIONS.lock() {
        if registrations.get(&hwnd) == Some(&token) {
            registrations.remove(&hwnd);
        }
    }
}

fn remove_stale_registration(hwnd: isize) {
    let stale = ACTIVE_REGISTRATIONS
        .lock()
        .ok()
        .and_then(|mut registrations| registrations.remove(&hwnd));
    let Some(token) = stale else {
        return;
    };

    if let Ok(manager) = manager_for_window(HWND(hwnd)) {
        let _ = manager.RemoveDataRequested(token);
    }
}

fn remove_current_registration(hwnd: isize, active_token: &Mutex<Option<i64>>) {
    let token = active_token
        .lock()
        .ok()
        .and_then(|mut token| token.take());
    let Some(token) = token else {
        return;
    };

    if let Ok(manager) = manager_for_window(HWND(hwnd)) {
        let _ = manager.RemoveDataRequested(token);
    }
    forget_registration(hwnd, token);
}

fn manager_for_window(hwnd: HWND) -> ::windows::core::Result<DataTransferManager> {
    let interop: IDataTransferManagerInterop =
        factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    unsafe { interop.GetForWindow(hwnd) }
}

/// `StorageFile::GetFileFromPathAsync` rejects Win32 extended-length (`\\?\`)
/// paths. Remove that prefix while preserving UNC paths.
fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    const VERBATIM: &str = r"\\?\";
    const VERBATIM_UNC: &str = r"\\?\UNC\";

    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let verbatim: Vec<u16> = VERBATIM.encode_utf16().collect();
    let verbatim_unc: Vec<u16> = VERBATIM_UNC.encode_utf16().collect();

    if wide.starts_with(&verbatim_unc) {
        let mut rebuilt: Vec<u16> = r"\\".encode_utf16().collect();
        rebuilt.extend_from_slice(&wide[verbatim_unc.len()..]);
        PathBuf::from(OsString::from_wide(&rebuilt))
    } else if wide.starts_with(&verbatim) {
        PathBuf::from(OsString::from_wide(&wide[verbatim.len()..]))
    } else {
        path.to_path_buf()
    }
}
