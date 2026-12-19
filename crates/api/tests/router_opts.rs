//! Router options and the schema compatibility window: the default LAN
//! router filters public peers, while the open router (for an embedding
//! server that authenticates devices itself) drops pairing and the peer
//! filter; `schema_verdict` implements the window rules of MIN_COMPAT_SCHEMA.

use axum::body::{to_bytes, Body};
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode};
use finance_api::{router, router_with, ApiState, PairingHub, RouterOpts};
use finance_storage::db as dbm;
use finance_storage::migrations::MIN_COMPAT_SCHEMA;
use serde_json::{json, Value};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use tower::ServiceExt;

// Key store and tests share the process — install once.
static INIT: Mutex<()> = Mutex::new(());

fn state() -> ApiState {
    let _g = INIT.lock().unwrap();
    finance_storage::secrets::install_key_store(|_| Ok(Some(vec![7u8; 32])), |_, _| Ok(()));
    let db = Arc::new(dbm::Db::open_memory(Some(&[7u8; 32])).unwrap());
    ApiState {
        db,
        hub: Arc::new(PairingHub::new()),
    }
}

fn with_peer(req: Request<Body>, ip: [u8; 4]) -> Request<Body> {
    let mut req = req;
    req.extensions_mut()
        .insert(MockConnectInfo(SocketAddr::from((
            Ipv4Addr::from(ip),
            40000,
        ))));
    req
}

async fn get(app: axum::Router, uri: &str, peer: Option<[u8; 4]>) -> (StatusCode, Value) {
    let mut req = Request::get(uri).body(Body::empty()).unwrap();
    if let Some(ip) = peer {
        req = with_peer(req, ip);
    }
    let resp = app.oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(json!({})))
}

#[test]
fn verdict_rules() {
    use finance_api::schema_verdict as v;
    assert_eq!(v(None, 9, 8), Ok(())); // very old client without a version
    assert_eq!(v(Some(9), 9, 8), Ok(()));
    assert_eq!(v(Some(8), 9, 8), Ok(())); // older, but inside the window
    assert_eq!(v(Some(7), 9, 8), Err("client_outdated"));
    assert_eq!(v(Some(10), 9, 8), Err("host_outdated"));
}

#[tokio::test]
async fn default_router_rejects_public_peer() {
    let app = router(state());
    let (status, body) = get(app, "/api/v1/hello", Some([8, 8, 8, 8])).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"], "not_lan");
}

#[tokio::test]
async fn open_router_needs_no_connect_info_and_has_no_pairing() {
    let app = router_with(state(), RouterOpts { lan_only: false });

    // No ConnectInfo at all — the embedding server terminates real TCP
    // connections itself; hello must still answer.
    let (status, body) = get(app.clone(), "/api/v1/hello", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["minClientSchema"].as_i64(), Some(MIN_COMPAT_SCHEMA));

    // Code pairing is LAN-only and must not exist on the open router.
    let resp = app
        .oneshot(
            Request::post("/api/v1/pair")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({"code": "123456", "name": "dev", "platform": "test"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}
