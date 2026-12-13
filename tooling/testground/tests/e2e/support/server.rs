//! SurrealDB's engine in this process, behind the HTTP routes the SDK calls,
//! so the CLI connects and signs in as it does to a server of its own.

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{get, post};
use std::future::ready;
use std::sync::{Arc, OnceLock, mpsc};
use surrealdb_core::channel;
use surrealdb_core::dbs::Session;
use surrealdb_core::env::VERSION;
use surrealdb_core::iam::verify;
use surrealdb_core::kvs::Datastore;
use surrealdb_core::rpc::RpcProtocol;
use surrealdb_rpc::headers::{DB, NS};
use surrealdb_rpc::{DbResponse, DbResult, Request, wire};
use surrealdb_types::{HashMap, SurrealValue, Value};
use tokio::sync::RwLock;
use uuid::Uuid;

/// The root user the database starts with.
pub const USER: &str = "root";
pub const PASSWORD: &str = "root";

/// The address of the database, started by the first test that asks for it.
/// Its data lives in memory and ends with the test process.
pub fn address() -> &'static str {
    static ADDRESS: OnceLock<String> = OnceLock::new();
    ADDRESS.get_or_init(|| {
        let (bound, address) = mpsc::channel();
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_stack_size(STACK)
                .build()
                .unwrap()
                .block_on(serve(&bound));
        });
        address.recv().expect("the test database should start")
    })
}

/// SurrealDB's query planner recurses deeper than a default thread stack
/// allows in an unoptimized build.
const STACK: usize = 10 * 1024 * 1024;

async fn serve(bound: &mpsc::Sender<String>) {
    // The tasks start after the version is recorded: a write before it makes
    // the store look like one from an older release.
    let datastore = Datastore::builder()
        .with_auth(true)
        .without_maintenance_tasks()
        .build_with_path("memory")
        .await
        .unwrap();
    datastore.check_version().await.unwrap();
    datastore.bootstrap().await.unwrap();
    datastore.start_maintenance_tasks_checked().await.unwrap();
    datastore
        .initialise_credentials(USER, PASSWORD)
        .await
        .unwrap();
    // Level 4 refuses to change a field over existing rows without a
    // `MIGRATE` clause, which schemasync does not write.
    datastore
        .execute("ALTER SYSTEM COMPATIBILITY 3", &Session::owner(), None)
        .await
        .unwrap()
        .remove(0)
        .result
        .unwrap();

    let database = Arc::new(Database {
        datastore,
        sessions: HashMap::new(),
    });
    let routes = Router::new()
        .route("/health", get(|| ready(StatusCode::OK)))
        .route("/rpc", post(rpc))
        .route("/export", post(export))
        .with_state(database);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    bound
        .send(listener.local_addr().unwrap().to_string())
        .unwrap();
    axum::serve(listener, routes).await.unwrap();
}

/// The engine, and the session of each connected client.
struct Database {
    datastore: Arc<Datastore>,
    sessions: HashMap<Uuid, Arc<RwLock<Session>>>,
}

impl RpcProtocol for Database {
    fn kvs(&self) -> &Datastore {
        &self.datastore
    }

    fn kvs_arc(&self) -> Arc<Datastore> {
        Arc::clone(&self.datastore)
    }

    fn version_data(&self) -> DbResult {
        DbResult::Other(Value::String(format!("surrealdb-{VERSION}")))
    }

    fn session_map(&self) -> &HashMap<Uuid, Arc<RwLock<Session>>> {
        &self.sessions
    }

    fn cleanup_lqs(&self, _: &Uuid) -> impl Future<Output = ()> + Send {
        ready(())
    }

    fn cleanup_all_lqs(&self) -> impl Future<Output = ()> + Send {
        ready(())
    }
}

type Refusal = (StatusCode, String);

fn bad_request(problem: impl std::fmt::Display) -> Refusal {
    (StatusCode::BAD_REQUEST, problem.to_string())
}

async fn rpc(State(database): State<Arc<Database>>, body: Bytes) -> Result<Vec<u8>, Refusal> {
    let Value::Object(envelope) = wire::decode(&body).map_err(bad_request)? else {
        return Err(bad_request("the request is not an object"));
    };
    let request = Request::from_object(envelope).map_err(bad_request)?;
    let client_session = request.session_id.map(Uuid::from);
    let session = client_session.ok_or_else(|| bad_request("the request names no session"))?;
    let result = database
        .execute(
            request.txn.map(Uuid::from),
            session,
            client_session,
            request.method,
            request.params,
        )
        .await;
    let response = DbResponse::new(request.id, client_session, result);
    surrealdb_types::cbor::encode_v2(response.into_value()).map_err(bad_request)
}

async fn export(
    State(database): State<Arc<Database>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Vec<u8>, Refusal> {
    let named = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let unauthorized = || (StatusCode::UNAUTHORIZED, "sign in first".to_owned());
    let token = named(header::AUTHORIZATION.as_str())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(unauthorized)?;
    let mut session = Session::default();
    verify::token(&database.datastore, &mut session, token)
        .await
        .map_err(|_| unauthorized())?;
    session.ns = named(NS).map(str::to_owned);
    session.db = named(DB).map(str::to_owned);

    let config = serde_json::from_slice::<serde_json::Value>(&body).map_err(bad_request)?;
    let config =
        surrealdb_rpc::export::Config::from_value(config.into_value()).map_err(bad_request)?;
    let (sender, receiver) = channel::unbounded();
    let job = database
        .datastore
        .export_with_config(&session, sender, config)
        .await
        .map_err(bad_request)?;
    job.await.map_err(bad_request)?;
    let mut dump = Vec::new();
    while let Ok(chunk) = receiver.recv().await {
        dump.extend(chunk);
    }
    Ok(dump)
}
