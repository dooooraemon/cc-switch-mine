use std::future::Future;
use std::sync::{mpsc, Arc};
use std::task::Context;
use std::time::Duration;

use tauri::Manager;

use crate::app_config::AppType;
use crate::database::Database;
use crate::provider::{Provider, UniversalProvider};
use crate::services::model_pricing::{ModelPricingInfo, ModelsDevSyncResult};
use crate::store::AppState;
use crate::test_support;

/// Isolated test home wrapper for command startup concurrency tests.
pub(super) struct TestHome {
    _home: test_support::TestHome,
}

impl TestHome {
    pub(super) fn new() -> Self {
        let home = test_support::TestHome::new();
        Self { _home: home }
    }
}

/// Hold the same connection mutex as session sync, then poll the actual command.
/// It must yield before the lock is released, including on a single-thread runtime.
/// The watchdog only prevents a regression from hanging the test process.
fn while_connection_locked<F: Future>(db: &Arc<Database>, name: &str, command: F) -> F::Output {
    // Clear the in-memory read cache so consecutive queries (e.g. get_current_provider
    // followed by get_app_mode) must hit SQLite and block on `db.conn` rather than
    // racing to completion on a cache hit before the first poll returns.
    db.read_cache.invalidate_all();
    let (locked_tx, locked_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let db = db.clone();
    let holder = std::thread::spawn(move || {
        let _guard = db.conn.lock().unwrap();
        locked_tx.send(()).unwrap();
        release_rx.recv_timeout(Duration::from_secs(5)).is_ok()
    });
    locked_rx.recv_timeout(Duration::from_secs(5)).unwrap();

    let mut command = std::pin::pin!(command);
    let first_poll = command
        .as_mut()
        .poll(&mut Context::from_waker(futures::task::noop_waker_ref()));
    let _ = release_tx.send(());
    let released_by_caller = holder.join().unwrap();
    assert!(
        released_by_caller,
        "{name} blocked its polling thread on the database lock"
    );
    assert!(
        first_poll.is_pending(),
        "{name} must wait asynchronously for the database"
    );

    tauri::async_runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(5), command)
            .await
            .unwrap_or_else(|_| panic!("{name} did not complete after releasing the database"))
    })
}

#[test]
#[serial_test::serial]
fn startup_database_commands_yield_during_session_sync_contention() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id(
        "test-provider".into(),
        "Test provider".into(),
        serde_json::json!({}),
        None,
    );
    db.save_provider(&AppType::Agy, &provider).unwrap();
    for app in [AppType::Claude, AppType::Codex] {
        db.save_provider(&app, &provider).unwrap();
        db.set_current_provider(&app, &provider.id).unwrap();
    }
    let app = tauri::test::mock_builder()
        .manage(AppState::new(db.clone()))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();

    macro_rules! query {
        ($name:ident $(, $arg:expr)*) => {
            while_connection_locked(&db, stringify!($name), super::$name(app.state() $(, $arg)*))
                .unwrap()
        };
    }

    let providers = query!(get_providers, "agy".into());
    assert_eq!(providers[&provider.id].name, provider.name);
    assert_eq!(query!(get_current_provider, "claude".into()), provider.id);
    let mode = query!(get_app_mode, "codex".into());
    assert_eq!(mode.mode, "direct");
    assert_eq!(mode.direct_provider_id, Some(provider.id));

    let pricing = ModelPricingInfo {
        model_id: "issue-9084-test-model".into(),
        display_name: "Test model".into(),
        input_cost_per_million: "1".into(),
        output_cost_per_million: "2".into(),
        cache_read_cost_per_million: "0".into(),
        cache_creation_cost_per_million: "0".into(),
    };
    let sync = query!(get_models_dev_sync_config);
    let source = sync.config.source;
    query!(save_models_dev_sync_config, sync.config);
    assert_eq!(
        query!(
            record_models_dev_sync_result,
            source,
            false,
            ModelsDevSyncResult::Success {
                synced_at: 1234,
                entries: vec![pricing.clone()]
            }
        ),
        Some(1)
    );
    let prices = query!(get_model_pricing);
    assert!(prices
        .iter()
        .any(|entry| entry.model_id == pricing.model_id));
    query!(
        record_models_dev_sync_result,
        source,
        false,
        ModelsDevSyncResult::Failure {
            error: "offline".into()
        }
    );
    let sync = query!(get_models_dev_sync_config);
    assert_eq!(sync.config.last_sync_at, Some(1234));
    assert_eq!(sync.config.last_sync_error.as_deref(), Some("offline"));
    query!(delete_model_pricing, pricing.model_id);

    // Validation errors must still reach the caller after moving work off-thread.
    assert!(
        tauri::async_runtime::block_on(super::get_providers(app.state(), "invalid".into()))
            .is_err()
    );
    let error = tauri::async_runtime::block_on(super::record_models_dev_sync_result(
        app.state(),
        source,
        false,
        ModelsDevSyncResult::Success {
            synced_at: 2345,
            entries: vec![ModelPricingInfo {
                model_id: String::new(),
                ..pricing
            }],
        },
    ))
    .unwrap_err();
    assert!(matches!(
        error,
        crate::error::AppError::Localized {
            key: "usage.modelIdRequired",
            ..
        }
    ));
}

/// Representative commands per page a user can reach while session sync still
/// holds the lock: Skills, icon picker, universal providers, endpoint speed test,
/// profiles, network settings, MCP connectivity.
#[test]
#[serial_test::serial]
fn remaining_database_commands_yield_during_session_sync_contention() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id(
        "test-provider".into(),
        "Test provider".into(),
        serde_json::json!({}),
        None,
    );
    for app in [AppType::Claude, AppType::Codex] {
        db.save_provider(&app, &provider).unwrap();
        db.set_current_provider(&app, &provider.id).unwrap();
    }
    let app = tauri::test::mock_builder()
        .manage(AppState::new(db.clone()))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();

    macro_rules! query {
        ($name:ident $(, $arg:expr)*) => {
            while_connection_locked(&db, stringify!($name), super::$name(app.state() $(, $arg)*))
                .unwrap()
        };
    }
    // Skill commands take the state last.
    macro_rules! skill_query {
        ($name:ident $(, $arg:expr)*) => {
            while_connection_locked(&db, stringify!($name), super::$name($($arg,)* app.state()))
                .unwrap()
        };
    }

    assert!(query!(get_custom_icons).is_empty());
    assert_eq!(query!(get_global_proxy_url), None);
    assert!(query!(get_universal_providers).is_empty());
    assert!(query!(get_custom_endpoints, "claude".into(), provider.id.clone()).is_empty());
    assert!(query!(ensure_claude_desktop_official_provider));
    let batch = query!(
        start_mcp_connectivity_checks,
        Vec::new(),
        tauri::ipc::Channel::new(|_| Ok(()))
    );
    assert!(!batch.is_empty());

    assert!(skill_query!(get_installed_skills).is_empty());
    skill_query!(scan_unmanaged_skills);
    assert!(skill_query!(get_skill_repos).is_empty());
    let repo = crate::services::skill::SkillRepo {
        host: "github.com".into(),
        owner: "octocat".into(),
        name: "skills".into(),
        branch: "main".into(),
        enabled: true,
    };
    assert!(skill_query!(add_skill_repo, repo));
    assert_eq!(skill_query!(get_skill_repos).len(), 1);
    assert!(skill_query!(
        remove_skill_repo,
        "octocat".into(),
        "skills".into()
    ));

    // Validation errors must still reach the caller after moving work off-thread.
    assert!(tauri::async_runtime::block_on(super::get_custom_endpoints(
        app.state(),
        "invalid".into(),
        provider.id
    ))
    .is_err());
}

/// Profile and universal-provider mutations are read-modify-write and used to
/// queue on the main thread; now they must queue on their serial locks.
#[test]
#[serial_test::serial]
fn profile_and_universal_mutations_wait_for_their_serial_locks() {
    let _home = TestHome::new();
    let db = Arc::new(Database::memory().unwrap());
    let provider = Provider::with_id(
        "test-provider".into(),
        "Test provider".into(),
        serde_json::json!({}),
        None,
    );
    db.save_provider(&AppType::Claude, &provider).unwrap();
    db.set_current_provider(&AppType::Claude, &provider.id)
        .unwrap();
    let app = tauri::test::mock_builder()
        .manage(AppState::new(db.clone()))
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();

    fn while_serialized<F: Future>(
        lock: &'static tokio::sync::Mutex<()>,
        name: &str,
        command: F,
    ) -> F::Output {
        let guard = tauri::async_runtime::block_on(lock.lock());
        let mut command = std::pin::pin!(command);
        let first_poll = command
            .as_mut()
            .poll(&mut Context::from_waker(futures::task::noop_waker_ref()));
        drop(guard);
        assert!(
            first_poll.is_pending(),
            "{name} must wait for the serial lock"
        );
        // tokio hands the released permit straight to the queued waiter.
        assert!(
            lock.try_lock().is_err(),
            "{name} must be queued on the serial lock"
        );
        tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(5), command)
                .await
                .unwrap_or_else(|_| panic!("{name} did not complete after releasing the lock"))
        })
    }

    let universal: UniversalProvider = serde_json::from_value(serde_json::json!({
        "id": "universal-test",
        "name": "Universal",
        "providerType": "custom",
        "apps": {},
        "baseUrl": "https://example.invalid/v1",
        "apiKey": "test",
    }))
    .unwrap();
    let state = app.state::<AppState>();
    assert!(while_serialized(
        &super::provider::UNIVERSAL_LOCK,
        "upsert_universal_provider",
        super::provider::universal_mutation(&state, move |state| {
            crate::services::ProviderService::upsert_universal(state, universal)
        }),
    )
    .unwrap());
    assert!(db
        .get_universal_provider("universal-test")
        .unwrap()
        .is_some());
}
