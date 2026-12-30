//! Opens a project in a running TUMR Mate, for work on Mate itself (AP-03), until `tumr mate start`
//! does it (TMW-03).
//!
//! `cargo run -p tumr-mate --example open -- <adb port> <serial> <engine> <name> [file or url] [component]`
//! with the engine `apk`, `flutter`, `react-native`, `web`; or only `close`, `hello`, `events`.

use std::path::Path;
use std::time::{Duration, Instant};

use tumr_mate::link::{Engine, Link, Project};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let link = Link {
        adb_port: arg(0).and_then(|p| p.parse().ok()).expect("adb port"),
        serial: arg(1).expect("serial").into(),
        package: "com.tumr.mate".into(),
    };
    let engine = match arg(2) {
        Some("apk") => Engine::Apk,
        Some("flutter") => Engine::Flutter,
        Some("react-native") => Engine::ReactNative,
        Some("web") => Engine::Web,
        Some("hello") => return println!("{:?}", link.hello()),
        Some("events") => {
            let end = link.events(
                None,
                |p| println!("open: {p:?}"),
                |e| {
                    println!("{} {:?} {} {}", e.seq, e.kind, e.project, e.text);
                    true
                },
            );
            return println!("{end:?}");
        }
        _ => return println!("close: {:?}", link.close()),
    };
    let name = arg(3).expect("name");
    let from_file = matches!(engine, Engine::Apk | Engine::Flutter);
    let project = Project {
        id: name.to_lowercase().replace(' ', "-"),
        name: name.into(),
        engine,
        url: arg(4).filter(|_| !from_file).map(Into::into),
        component: arg(5).map(Into::into),
        entry: None,
        config: None,
        activity: None,
        demo: false,
        sdk: String::new(),
        icon: None,
    };
    let start = Instant::now();
    let answer = link
        .wait_ready(Duration::from_secs(20), || {
            println!("TUMR Mate is starting");
        })
        .and_then(|hello| link.open(hello, &project, arg(4).filter(|_| from_file).map(Path::new)));
    println!("{name}: {answer:?} after {:?}", start.elapsed());
}
