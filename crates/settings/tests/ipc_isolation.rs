//! The IPC of the settings application in a namespace of its own (`tessera_ipc::isolate`): the
//! tests see only the daemon and FX service they serve themselves, never a Tessera that runs on
//! the machine. Its own test binary, so that the test daemon cannot answer the tests of the
//! library (they expect that nothing runs).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use tessera_ipc::{Client, FxRequest, PROTOCOL_VERSION, Reply, Request, Response, SERVICE_DAEMON, SERVICE_FX};
use tessera_settings::backend::ipc::{self, DaemonStatus, PackageKind};
use tessera_settings::worker::{Event, Job, Worker};

fn wait_for(service: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Client::connect(service, Duration::from_millis(100)).is_err() {
        assert!(Instant::now() < deadline, "the test {service} service did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_settings_application_reaches_only_the_services_of_its_namespace() {
    let namespace = tessera_ipc::isolate().expect("isolated before any endpoint is used");
    assert!(tessera_ipc::endpoint(SERVICE_DAEMON).contains(namespace));

    // Nothing serves the namespace yet, whether or not Tessera runs on this machine.
    assert_eq!(ipc::ping(), DaemonStatus::NotRunning);
    assert!(matches!(ipc::fx_packages(PackageKind::Wallpapers), Err(ipc::IpcError::NotRunning(_))));

    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    runtime.spawn(tessera_ipc::serve(
        SERVICE_DAEMON,
        |request: Request| async move {
            Reply::Response(match request {
                Request::Ping => Response::Pong { version: "0.0.0-isolated".into(), protocol: PROTOCOL_VERSION },
                _ => Response::error("a test daemon"),
            })
        },
        tokio::sync::broadcast::channel(4).0,
    ));
    runtime.spawn(tessera_ipc::serve(
        SERVICE_FX,
        |request: FxRequest| async move {
            Reply::Response(match request {
                FxRequest::ListWallpapers => {
                    Response::Json { value: serde_json::json!([{ "name": "isolated-wallpaper", "params": [] }]) }
                }
                FxRequest::ListEffects => Response::Json { value: serde_json::json!([]) },
                _ => Response::error("a test FX service"),
            })
        },
        tokio::sync::broadcast::channel(4).0,
    ));
    wait_for(SERVICE_DAEMON);
    wait_for(SERVICE_FX);

    assert_eq!(ipc::ping(), DaemonStatus::Running { version: "0.0.0-isolated".into() });
    let dir = std::env::temp_dir().join(format!("tessera-settings-isolation-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let worker = Worker::start(&dir.join("tessera.toml"), Arc::new(|| {}));
    worker.send(Job::Packages { extra_dirs: Vec::new() });
    let deadline = Instant::now() + Duration::from_secs(10);
    let packages = loop {
        if let Some(Event::Packages(p)) = worker.poll().into_iter().find(|e| matches!(e, Event::Packages(_))) {
            break p;
        }
        assert!(Instant::now() < deadline, "no package list");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(packages.from_service, "the list comes from the test FX service");
    assert!(packages.wallpaper("isolated-wallpaper").is_some());
    assert!(packages.wallpaper("aurora").is_none(), "not the list of an installed tessera-fx");
    drop(worker);
    runtime.shutdown_background();
    let _ = std::fs::remove_dir_all(&dir);
}
