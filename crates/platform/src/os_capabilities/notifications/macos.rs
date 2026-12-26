//! macOS `UNUserNotificationCenter` notification cancellation (zero subprocesses).

#![allow(unsafe_code)]

use ironside_core::os_capabilities::{OsCapabilityError, OsCapabilityResult};
use objc2::msg_send;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSString;

use super::parse_numeric_notification_id;

fn has_valid_app_bundle() -> bool {
    unsafe {
        AnyClass::get(c"NSBundle").is_some_and(|cls| {
            let main: *mut AnyObject = msg_send![cls, mainBundle];
            if main.is_null() {
                return false;
            }
            let bid: *mut NSString = msg_send![main, bundleIdentifier];
            let path: *mut NSString = msg_send![main, bundlePath];
            !bid.is_null()
                && !(*bid).to_string().is_empty()
                && !path.is_null()
                && (*path).to_string().ends_with(".app")
        })
    }
}

pub fn cancel(id: &str) -> OsCapabilityResult<bool> {
    autoreleasepool(|_| {
        if !has_valid_app_bundle() {
            return Err(OsCapabilityError::Unavailable);
        }
        let center_cls =
            AnyClass::get(c"UNUserNotificationCenter").ok_or(OsCapabilityError::Unavailable)?;
        let array_cls = AnyClass::get(c"NSMutableArray").ok_or(OsCapabilityError::Unavailable)?;

        unsafe {
            let center: *mut AnyObject = msg_send![center_cls, currentNotificationCenter];
            if center.is_null() {
                return Err(OsCapabilityError::Unavailable);
            }
            let ids: *mut AnyObject = msg_send![array_cls, array];
            if ids.is_null() {
                return Err(OsCapabilityError::Unavailable);
            }
            let primary = NSString::from_str(id);
            let _: () = msg_send![ids, addObject: &*primary];
            if let Some(num) = parse_numeric_notification_id(id) {
                let prefixed = format!("ironside-notify-{num}");
                if prefixed != id {
                    let alt = NSString::from_str(&prefixed);
                    let _: () = msg_send![ids, addObject: &*alt];
                }
            }
            let _: () = msg_send![center, removeDeliveredNotificationsWithIdentifiers: ids];
            let _: () = msg_send![center, removePendingNotificationRequestsWithIdentifiers: ids];
            Ok(true)
        }
    })
}
