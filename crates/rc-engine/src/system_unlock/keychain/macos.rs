//! macOS: the login keychain, an entry of this Mac that iCloud never carries elsewhere. macOS may ask
//! the person before another program, or a changed rCommander, reads it.

use security_framework::{
    base::Error,
    passwords::{
        PasswordOptions, delete_generic_password_options, generic_password,
        set_generic_password_options,
    },
};
use zeroize::Zeroizing;

use super::{DeviceKey, KeychainError};

/// The service the entries stand under in Keychain Access.
const SERVICE: &str = "rCommander";

/// `errSecItemNotFound`.
const NOT_FOUND: i32 = -25300;
/// `errSecUserCanceled`, `errSecAuthFailed`, `errSecInteractionNotAllowed`.
const REFUSED: [i32; 3] = [-128, -25293, -25308];

fn failed(error: Error) -> KeychainError {
    match error.code() {
        NOT_FOUND => KeychainError::NotFound,
        code if REFUSED.contains(&code) => KeychainError::Refused,
        code => KeychainError::Failed(i64::from(code)),
    }
}

fn options(name: &str) -> PasswordOptions {
    let mut options = PasswordOptions::new_generic_password(SERVICE, name);
    options.set_access_synchronized(Some(false));
    options
}

pub(super) fn write(name: &str, key: &DeviceKey) -> Result<(), KeychainError> {
    let mut options = options(name);
    options.set_label(name);
    set_generic_password_options(key, options).map_err(failed)
}

pub(super) fn read(name: &str) -> Result<DeviceKey, KeychainError> {
    generic_password(options(name))
        .map(Zeroizing::new)
        .map_err(failed)
}

pub(super) fn delete(name: &str) -> Result<(), KeychainError> {
    delete_generic_password_options(options(name)).map_err(failed)
}
