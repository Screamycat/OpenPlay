use crate::daemon::DaemonEmitter;
use crate::db::Database;
use crate::gamepad::NativeGamepadSnapshot;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jstring;
use jni::JNIEnv;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

struct AndroidCoreRuntime {
    rt: tokio::runtime::Runtime,
    db: Arc<Database>,
    emitter: DaemonEmitter,
    native_gamepad: Arc<Mutex<NativeGamepadSnapshot>>,
}

static CORE_RUNTIME: OnceLock<AndroidCoreRuntime> = OnceLock::new();

/// Initializes `openplay-core` inside Android (SQLite DB, Tokio runtime, background sync workers,
/// and JNI event forwarding back to `com.openplay.app.OpenPlayCore`).
#[no_mangle]
pub extern "system" fn Java_com_openplay_app_OpenPlayCore_nativeInit(
    mut env: JNIEnv,
    _class: JClass,
    data_dir: JString,
    cache_dir: JString,
    device_name: JString,
    os_version: JString,
    callback_obj: JObject,
) -> jstring {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("OpenPlayCore"),
    );

    if CORE_RUNTIME.get().is_some() {
        return env
            .new_string("OK")
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut());
    }

    let data_dir_str: String = match env.get_string(&data_dir) {
        Ok(s) => s.into(),
        Err(e) => {
            return env
                .new_string(format!("ERR: invalid data_dir: {}", e))
                .map(|s| s.into_raw())
                .unwrap_or(std::ptr::null_mut());
        }
    };
    let cache_dir_str: String = match env.get_string(&cache_dir) {
        Ok(s) => s.into(),
        Err(_) => data_dir_str.clone(),
    };
    let device_name_str: String = env
        .get_string(&device_name)
        .map(|s| s.into())
        .unwrap_or_else(|_| "Android Device".to_string());
    let os_version_str: String = env
        .get_string(&os_version)
        .map(|s| s.into())
        .unwrap_or_else(|_| "Android".to_string());

    crate::paths::init_android_env(
        PathBuf::from(&data_dir_str),
        PathBuf::from(&cache_dir_str),
        device_name_str,
        os_version_str,
    );

    let db = match Database::new() {
        Ok(d) => Arc::new(d),
        Err(e) => {
            log::error!("Failed to initialize OpenPlay SQLite DB: {}", e);
            return env
                .new_string(format!("ERR: db init failed: {}", e))
                .map(|s| s.into_raw())
                .unwrap_or(std::ptr::null_mut());
        }
    };

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            log::error!("Failed to build Tokio runtime: {}", e);
            return env
                .new_string(format!("ERR: tokio init failed: {}", e))
                .map(|s| s.into_raw())
                .unwrap_or(std::ptr::null_mut());
        }
    };

    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel::<String>(256);
    let emitter = DaemonEmitter::new(event_tx);
    let native_gamepad = Arc::new(Mutex::new(NativeGamepadSnapshot::default()));

    // Spawn event forwarder thread attached to JVM so Rust backend events reach Kotlin/WebView
    if !callback_obj.is_null() {
        if let (Ok(jvm), Ok(global_cb)) = (env.get_java_vm(), env.new_global_ref(&callback_obj)) {
            let cb_ref: GlobalRef = global_cb;
            rt.spawn(async move {
                while let Some(event_json) = event_rx.recv().await {
                    if let Ok(mut jni_env) = jvm.attach_current_thread() {
                        if let Ok(jstr) = jni_env.new_string(&event_json) {
                            let obj_val = JValue::Object(&jstr);
                            let _ = jni_env.call_method(
                                cb_ref.as_obj(),
                                "onCoreEvent",
                                "(Ljava/lang/String;)V",
                                &[obj_val],
                            );
                        }
                    }
                }
            });
        }
    }

    // Start the same background workers (startup library sync, periodic backups, cloud sync)
    {
        let _guard = rt.enter();
        crate::daemon::spawn_background_workers(db.clone(), emitter.clone());
    }

    let _ = CORE_RUNTIME.set(AndroidCoreRuntime {
        rt,
        db,
        emitter,
        native_gamepad,
    });

    log::info!("OpenPlay Android Core initialized at {}", data_dir_str);
    env.new_string("OK")
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// Executes a single OpenPlay JSON-RPC request through `daemon::execute_rpc_line` and returns the JSON response.
#[no_mangle]
pub extern "system" fn Java_com_openplay_app_OpenPlayCore_nativeInvoke(
    mut env: JNIEnv,
    _class: JClass,
    request_json: JString,
) -> jstring {
    let req_str: String = match env.get_string(&request_json) {
        Ok(s) => s.into(),
        Err(e) => {
            let err_json = serde_json::json!({
                "id": null,
                "error": format!("Invalid JNI request string: {}", e)
            })
            .to_string();
            return env
                .new_string(err_json)
                .map(|s| s.into_raw())
                .unwrap_or(std::ptr::null_mut());
        }
    };

    let Some(core) = CORE_RUNTIME.get() else {
        let err_json = serde_json::json!({
            "id": null,
            "error": "OpenPlay Android Core is not initialized"
        })
        .to_string();
        return env
            .new_string(err_json)
            .map(|s| s.into_raw())
            .unwrap_or(std::ptr::null_mut());
    };

    let response_json = core.rt.block_on(crate::daemon::execute_rpc_line(
        &req_str,
        &core.db,
        &core.emitter,
        &core.native_gamepad,
    ));

    env.new_string(response_json)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
