//! macOS: give an unbundled run (`cargo run`) the app's real name and icon.
//!
//! A packaged `Sarphat.app` gets both from its Info.plist and icon.icns. A bare
//! binary would otherwise show up as "sarphat-app" with a generic Dock icon.

use objc2::{msg_send, AllocAnyThread};
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::{MainThreadMarker, NSBundle, NSData, NSProcessInfo, NSString};

const NAME: &str = "Sarphat";

fn bundled() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some()
}

/// Call before the application starts: AppKit reads the name for the app menu
/// and the Dock at launch.
pub fn set_app_name() {
    if bundled() {
        return;
    }
    let name = NSString::from_str(NAME);
    NSProcessInfo::processInfo().setProcessName(&name);
    if let Some(info) = NSBundle::mainBundle().infoDictionary() {
        // The main bundle's info dictionary is mutable at runtime; AppKit takes
        // the app menu title from CFBundleName.
        let key = NSString::from_str("CFBundleName");
        unsafe {
            let _: () = msg_send![&*info, setObject: &*name, forKey: &*key];
        }
    }
}

/// Call once the application is running: sets the Dock icon to the padded
/// macOS icon.
pub fn set_dock_icon() {
    if bundled() {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(bytes) = crate::assets::bytes("icon-macos.png") else { return };
    let data = NSData::with_bytes(&bytes);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}
