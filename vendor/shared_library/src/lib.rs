//! What portable-pty needs of the crate `shared_library`, with one difference: a library is looked
//! for in System32 alone, where the original follows Windows' general search order (RC-120-81).

#![cfg(windows)]
#![allow(
    unsafe_code,
    reason = "a function of a system library is reached through LoadLibraryExW and \
              GetProcAddress; every block says why it holds"
)]

use std::{ffi::CStr, io, os::windows::ffi::OsStrExt as _, path::Path, ptr};

use windows_sys::Win32::{
    Foundation::HMODULE,
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};

/// Why a library cannot be used.
#[derive(Debug, Clone)]
pub enum LoadingError {
    LibraryNotFound { descr: String },
    SymbolNotFound { symbol: String },
}

/// A library of System32. It stays loaded: the functions taken from it are kept for good.
pub struct SystemLibrary(HMODULE);

impl SystemLibrary {
    /// Opens `name`, a file name without a folder.
    ///
    /// # Errors
    ///
    /// `name` has a folder, or System32 has no such library.
    pub fn open(name: &Path) -> Result<Self, LoadingError> {
        let refused = |descr: String| LoadingError::LibraryNotFound { descr };
        if name.file_name() != Some(name.as_os_str()) {
            return Err(refused(format!("{} is no plain name", name.display())));
        }
        let wide: Vec<u16> = name.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call; the second argument is reserved
        // and null.
        let module =
            unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return Err(refused(io::Error::last_os_error().to_string()));
        }
        Ok(Self(module))
    }

    /// The address of the function `symbol`.
    ///
    /// # Errors
    ///
    /// The library exports no such function.
    pub fn symbol(&self, symbol: &CStr) -> Result<*const (), LoadingError> {
        // SAFETY: the module was loaded by `open` and is never freed; `symbol` is NUL-terminated.
        let address = unsafe { GetProcAddress(self.0, symbol.as_ptr().cast()) };
        address
            .map(|function| function as *const ())
            .ok_or_else(|| LoadingError::SymbolNotFound {
                symbol: symbol.to_string_lossy().into_owned(),
            })
    }
}

/// A struct of functions of one library, `open(path)` and a field for each function.
#[macro_export]
macro_rules! shared_library {
    ($name:ident, $(pub fn $function:ident($($argument:ident: $type:ty),* $(,)?) $(-> $answer:ty)?),+ $(,)?) => {
        #[allow(non_snake_case, reason = "the fields carry the functions' own names")]
        pub struct $name {
            $(pub $function: unsafe extern "system" fn($($type),*) $(-> $answer)?,)+
        }

        impl $name {
            pub fn open(path: &::std::path::Path) -> ::std::result::Result<Self, $crate::LoadingError> {
                let library = $crate::SystemLibrary::open(path)?;
                Ok(Self {
                    $($function: {
                        let symbol = concat!(stringify!($function), "\0").as_bytes();
                        let symbol = ::std::ffi::CStr::from_bytes_with_nul(symbol)
                            .expect("a function's name holds no NUL");
                        let address = library.symbol(symbol)?;
                        // SAFETY: the address of a function the library exports under this name,
                        // with the signature its caller declares; the library is never unloaded.
                        unsafe { ::std::mem::transmute::<*const (), _>(address) }
                    },)+
                })
            }
        }
    };
}
