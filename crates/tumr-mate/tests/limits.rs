//! TMW-09 / MATE-076: the lines of Android's log that name a limit, recorded with TUMR Mate on
//! API 36, and those of other apps that look the same.

use tumr_mate::limits::{met, Watched};

const MATE_PROCESS: u32 = 6316;

fn mate() -> Watched {
    Watched {
        package: "com.tumr.mate".into(),
        uid: Some(10_234),
        asks: false,
    }
}

/// The feature and its name in the line.
fn seen(line: &str) -> Option<(String, String)> {
    met(line, &mut mate(), |pid| pid == MATE_PROCESS).map(|m| (m.feature, m.what))
}

fn is(line: &str, feature: &str, what: &str) {
    assert_eq!(seen(line), Some((feature.into(), what.into())), "{line}");
}

#[test]
fn android_names_what_it_did_not_find() {
    is("12-25 18:19:09.565   805  1871 I ActivityTaskManager: START u0 {xflg=0x4 cmp=com.tumr.mate/com.example.kscreens.DetailActivity} with LAUNCH_MULTIPLE from uid 10234 (sr=92590634) result code=-92", "activities", "DetailActivity");
    is("12-25 18:19:55.968   805   837 W ActivityManager: Unable to start service Intent { xflg=0x4 cmp=com.tumr.mate/com.example.kservice.Sync } U=0: not found", "services", "Sync");
    // a phone with Android 17 adds who asked
    is("12-25 20:23:49.055  4093 10246 W ActivityManager: Unable to start service Intent { xflg=0x4 cmp=com.tumr.mate/com.example.kservice.Sync mCallingUid=10234 } U=0: not found", "services", "Sync");
    is("12-25 18:21:24.470  6316  6316 E ActivityThread: Failed to find provider info for com.example.jprovider.notes", "providers", "notes");
    is("12-25 18:22:55.577   805  1089 I ActivityTaskManager: START u0 {act=android.intent.action.VIEW dat=jlink://open/... xflg=0x4} with LAUNCH_MULTIPLE from uid 10234 (sr=156467933) result code=-91", "links", "jlink");
}

#[test]
fn the_same_from_another_app_is_none() {
    for line in [
        "12-25 18:21:24.470  1412  1500 E ActivityThread: Failed to find provider info for com.google.android.gms.phenotype",
        "12-25 18:22:55.577   805  1089 I ActivityTaskManager: START u0 {act=android.intent.action.VIEW dat=shop://open/... xflg=0x4} with LAUNCH_MULTIPLE from uid 10145 (sr=1) result code=-91",
        // a longer number that begins the same
        "12-25 18:22:55.577   805  1089 I ActivityTaskManager: START u0 {act=android.intent.action.VIEW dat=shop://open/... xflg=0x4} with LAUNCH_MULTIPLE from uid 102345 (sr=1) result code=-91",
        // a web page that no app opens is no matter of Mate
        "12-25 18:22:55.577   805  1089 I ActivityTaskManager: START u0 {act=android.intent.action.VIEW dat=https://example.com/... xflg=0x4} with LAUNCH_MULTIPLE from uid 10234 (sr=1) result code=-91",
        // MATE-120: Media3 asks on every device whether the phone is in a car
        "12-26 04:32:01.061  6316  6316 E ActivityThread: Failed to find provider info for androidx.car.app.connection",
        // it was opened
        "12-25 18:22:55.577   805  1089 I ActivityTaskManager: START u0 {cmp=com.tumr.mate/.MainActivity} with LAUNCH_SINGLE_TOP from uid 2000 (sr=1) result code=0",
        "",
    ] {
        assert_eq!(seen(line), None, "{line}");
    }
}

#[test]
fn a_refused_permission_counts_only_when_mate_asked_for_it() {
    let asks = |uid: u32| {
        format!("12-25 19:01:57.006   805  1888 I ActivityTaskManager: START u0 {{act=android.content.pm.action.REQUEST_PERMISSIONS xflg=0x4 pkg=com.google.android.permissioncontroller cmp=com.google.android.permissioncontroller/com.android.permissioncontroller.permission.ui.GrantPermissionsActivity (has extras)}} with LAUNCH_MULTIPLE from uid {uid} (rr=53735027) (BAL_ALLOW_VISIBLE_WINDOW) result code=0")
    };
    let none = "12-25 19:01:57.636  2080  2080 E GrantPermissionsViewModel: None of [android.permission.READ_CONTACTS] in {android.permission-group.CAMERA=[android.permission.CAMERA]}";
    let mut w = mate();
    assert_eq!(met(none, &mut w, |_| false), None);
    assert_eq!(met(&asks(10_234), &mut w, |_| false), None);
    let m = met(none, &mut w, |_| false).expect("Mate asked");
    assert_eq!(
        (m.feature.as_str(), m.what.as_str()),
        ("permissions", "READ_CONTACTS")
    );
    assert!(m.text("D:/x").contains("READ_CONTACTS"));
    assert_eq!(met(&asks(10_145), &mut w, |_| false), None);
    assert_eq!(met(none, &mut w, |_| false), None, "another app asked");
}

#[test]
fn a_module_or_view_that_mate_does_not_have() {
    is("12-25 19:11:20.549  6316  5076 E ReactNativeJS: { [Invariant Violation: View config not found for component `MissingMap`]", "views-missing", "MissingMap");
    is("12-25 18:45:40.157  6316 16450 E ReactNativeJS: { [Invariant Violation: TurboModuleRegistry.getEnforcing(...): 'TapLite' could not be found. Verify that a module by this name is registered in the native binary.]", "module-missing", "TapLite");
    is("12-25 18:46:29.992  6316 17038 E ReactNativeJS: { [Error: Cannot find native module 'PulseLite']", "module-missing", "PulseLite");
    is(
        "12-25 19:03:00.447  6316  6132 E flutter : [ERROR:flutter/runtime/dart_vm_initializer.cc(40)] Unhandled Exception: MissingPluginException(No implementation found for method beep on channel beep_lite)",
        "module-missing",
        "beep_lite",
    );
}
