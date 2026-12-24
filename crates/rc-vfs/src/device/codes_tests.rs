use jiff::civil::{DateTime, date};

use super::{failure, is_mass_storage, ole_date, still_there};
use crate::device::{DeviceError, DeviceResult};

fn at(year: i16, month: i8, day: i8, hour: i8, minute: i8) -> DateTime {
    date(year, month, day).at(hour, minute, 0, 0)
}

#[test]
fn an_unplugged_or_hung_device_is_unavailable() {
    for code in [0x8007_048F, 0x8007_001F, 0x802A_0006, 0x802A_0002] {
        assert!(
            matches!(failure(code), DeviceError::Unavailable),
            "0x{code:08X}"
        );
    }
}

#[test]
fn the_other_codes_keep_their_kind() {
    assert!(matches!(failure(0x8007_0002), DeviceError::NotFound));
    assert!(matches!(failure(0x8004_2009), DeviceError::NotFound));
    assert!(matches!(failure(0x8007_00B7), DeviceError::Exists));
    assert!(matches!(failure(0x8007_0005), DeviceError::Denied));
    assert!(matches!(failure(0x8000_4001), DeviceError::Unsupported(_)));
    assert!(matches!(failure(0x8007_04C7), DeviceError::Cancelled));
    match failure(0x8000_FFFF) {
        DeviceError::Io(error) => assert!(error.to_string().contains("0x8000FFFF")),
        other => panic!("an unknown code is an I/O error, not {other:?}"),
    }
}

/// RC-130-44: a file the phone deleted between the enumeration and its reading.
#[test]
fn an_object_that_went_away_is_left_out_of_its_folder() {
    let gone = || -> DeviceResult<u32> { Err(failure(0x8004_2009)) };
    assert_eq!(
        still_there([Ok(1), gone(), Ok(3)]).expect("the folder lists"),
        [1, 3]
    );
    assert!(still_there::<u32>([]).expect("an empty folder").is_empty());
    assert!(matches!(
        still_there([gone(), gone()]),
        Err(DeviceError::NotFound)
    ));
    assert!(matches!(
        still_there([Ok(1), Err(DeviceError::Unavailable), Ok(3)]),
        Err(DeviceError::Unavailable)
    ));
}

#[test]
fn an_ole_date_counts_days_from_1899() {
    assert_eq!(ole_date(0.0), Some(at(1899, 12, 30, 0, 0)));
    assert_eq!(ole_date(25_569.0), Some(at(1970, 1, 1, 0, 0)));
    assert_eq!(ole_date(45_658.75), Some(at(2025, 1, 1, 18, 0)));
    assert_eq!(ole_date(f64::NAN), None);
    assert_eq!(ole_date(f64::INFINITY), None);
}

#[test]
fn drives_with_a_letter_are_no_portable_device() {
    assert!(is_mass_storage(
        r"\\?\SWD#WPDBUSENUM#_??_USBSTOR#DISK&VEN_SANDISK&PROD_ULTRA#{53f56307}"
    ));
    assert!(!is_mass_storage(
        r"\\?\usb#vid_18d1&pid_4ee1&mi_00#8a1b2c3d#{6ac27878-a6fa-4155-ba85-f98f491d4f33}"
    ));
}
