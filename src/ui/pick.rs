use std::path::PathBuf;

#[cfg(windows)]
pub fn file(title: &str, kinds: &str) -> Option<PathBuf> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;

    #[repr(C)]
    struct OpenFileName {
        size: u32,
        owner: *mut c_void,
        instance: *mut c_void,
        filter: *const u16,
        custom_filter: *mut u16,
        max_custom_filter: u32,
        filter_index: u32,
        file: *mut u16,
        max_file: u32,
        file_title: *mut u16,
        max_file_title: u32,
        initial_dir: *const u16,
        title: *const u16,
        flags: u32,
        file_offset: u16,
        file_extension: u16,
        def_ext: *const u16,
        cust_data: isize,
        hook: *mut c_void,
        template_name: *const u16,
        reserved_ptr: *mut c_void,
        reserved: u32,
        flags_ex: u32,
    }
    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(data: *mut OpenFileName) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
    }
    const NO_CHANGE_DIR: u32 = 0x8;
    const HIDE_READ_ONLY: u32 = 0x4;
    const PATH_MUST_EXIST: u32 = 0x800;
    const FILE_MUST_EXIST: u32 = 0x1000;
    const EXPLORER: u32 = 0x80000;

    let filter: Vec<u16> = format!("{kinds}\0All files\0*.*\0\0").encode_utf16().collect();
    let title: Vec<u16> = format!("{title}\0").encode_utf16().collect();
    let mut file = vec![0u16; 32_768];
    let mut data: OpenFileName = unsafe { std::mem::zeroed() };
    data.size = std::mem::size_of::<OpenFileName>() as u32;
    data.owner = unsafe { GetForegroundWindow() };
    data.filter = filter.as_ptr();
    data.filter_index = 1;
    data.file = file.as_mut_ptr();
    data.max_file = file.len() as u32;
    data.title = title.as_ptr();
    data.flags = NO_CHANGE_DIR | HIDE_READ_ONLY | PATH_MUST_EXIST | FILE_MUST_EXIST | EXPLORER;
    if unsafe { GetOpenFileNameW(&mut data) } == 0 {
        return None;
    }
    let n = file.iter().position(|c| *c == 0)?;
    Some(OsString::from_wide(&file[..n]).into())
}

#[cfg(not(windows))]
pub fn file(_: &str, _: &str) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn folder() -> Option<PathBuf> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::ffi::OsStringExt;

    #[repr(C)]
    struct BrowseInfo {
        owner: *mut c_void,
        root: *const c_void,
        display: *mut u16,
        title: *const u16,
        flags: u32,
        hook: *mut c_void,
        param: isize,
        image: i32,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHBrowseForFolderW(info: *mut BrowseInfo) -> *mut c_void;
        fn SHGetPathFromIDListW(list: *const c_void, path: *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(p: *mut c_void);
    }
    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
    }
    const ONLY_FOLDERS: u32 = 0x1;
    const NEW_STYLE: u32 = 0x40;
    const MAX_PATH: usize = 260;

    let title: Vec<u16> = "Choose the folder for backups\0".encode_utf16().collect();
    let (mut name, mut path) = (vec![0u16; MAX_PATH], vec![0u16; MAX_PATH]);
    let mut info = BrowseInfo {
        owner: unsafe { GetForegroundWindow() }, root: std::ptr::null(), display: name.as_mut_ptr(), title: title.as_ptr(),
        flags: ONLY_FOLDERS | NEW_STYLE, hook: std::ptr::null_mut(), param: 0, image: 0,
    };
    let list = unsafe { SHBrowseForFolderW(&mut info) };
    if list.is_null() {
        return None;
    }
    let ok = unsafe { SHGetPathFromIDListW(list, path.as_mut_ptr()) } != 0;
    unsafe { CoTaskMemFree(list) };
    let n = path.iter().position(|c| *c == 0)?;
    (ok && n > 0).then(|| OsString::from_wide(&path[..n]).into())
}

#[cfg(not(windows))]
pub fn folder() -> Option<PathBuf> {
    None
}
