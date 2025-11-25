//! Order Server - Offchain order book for the Lean Intent Framework
//!
//! This service provides a simple REST API for publishing and discovering orders.
//! Orders are stored in-memory and indexed by their order_id (hash).

use alloy::primitives::keccak256;
use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post},
};
use borsh::{BorshDeserialize, BorshSerialize};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// MandateOutput represents a single output requirement in an order.
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, Clone, Debug)]
pub struct MandateOutput {
    pub oracle: [u8; 32],
    pub settler: [u8; 32],
    pub chain_id: u64,
    pub token: [u8; 32],
    pub amount: [u8; 32],
    pub recipient: [u8; 32],
    #[serde(default)]
    pub callback_data: Vec<u8>,
    #[serde(default)]
    pub context: Vec<u8>,
}

/// Input pair representing [token, amount] for an order input
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, Clone, Debug)]
pub struct InputPair {
    pub token: [u8; 32],
    pub amount: [u8; 32],
}

/// StandardOrder represents a complete OIF order.
#[derive(BorshDeserialize, BorshSerialize, Serialize, Deserialize, Clone, Debug)]
pub struct StandardOrder {
    pub user: [u8; 20],
    pub nonce: [u8; 32],
    pub origin_chain_id: u64,
    pub expires: u32,
    pub fill_deadline: u32,
    pub input_oracle: [u8; 20],
    pub inputs: Vec<InputPair>,
    pub outputs: Vec<MandateOutput>,
}

impl StandardOrder {
    /// Compute the order identifier using Borsh serialization + keccak256
    pub fn order_identifier(&self, chain_id: u64, escrow_address: &[u8; 20]) -> [u8; 32] {
        let order_bytes = borsh::to_vec(self).expect("Failed to serialize order");
        let mut packed = Vec::with_capacity(order_bytes.len() + 8 + 20);
        packed.extend_from_slice(&order_bytes);
        packed.extend_from_slice(&chain_id.to_le_bytes());
        packed.extend_from_slice(escrow_address);
        keccak256(&packed).into()
    }
}

/// Request to create a new order
#[derive(Deserialize)]
struct CreateOrderRequest {
    order: StandardOrder,
    chain_id: u64,
    escrow_address: [u8; 20],
}

/// Response for order creation
#[derive(Serialize)]
struct CreateOrderResponse {
    order_id: String,
    order: StandardOrder,
}

/// Stored order with metadata
#[derive(Clone, Serialize)]
struct StoredOrder {
    order_id: String,
    order: StandardOrder,
    chain_id: u64,
    escrow_address: [u8; 20],
    status: OrderStatus,
    created_at: u64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum OrderStatus {
    Open,
    Filled,
    Cancelled,
    Expired,
}

/// Query parameters for listing orders
#[derive(Deserialize, Default)]
struct ListOrdersQuery {
    status: Option<String>,
    chain_id: Option<u64>,
    user: Option<String>,
    limit: Option<usize>,
}

/// Application state with order storage
struct AppState {
    orders: RwLock<HashMap<String, StoredOrder>>,
}

async fn create_order(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateOrderRequest>,
) -> impl IntoResponse {
    let order_id = req.order.order_identifier(req.chain_id, &req.escrow_address);
    let order_id_hex = format!("0x{}", hex::encode(order_id));

    let stored = StoredOrder {
        order_id: order_id_hex.clone(),
        order: req.order.clone(),
        chain_id: req.chain_id,
        escrow_address: req.escrow_address,
        status: OrderStatus::Open,
        created_at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    };

    {
        let mut orders = state.orders.write().unwrap();
        if orders.contains_key(&order_id_hex) {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({"error": "Order already exists"})),
            )
                .into_response();
        }
        orders.insert(order_id_hex.clone(), stored);
    }

    (
        StatusCode::CREATED,
        Json(CreateOrderResponse {
            order_id: order_id_hex,
            order: req.order,
        }),
    )
        .into_response()
}

async fn get_order(
    State(state): State<Arc<AppState>>,
    Path(order_id): Path<String>,
) -> impl IntoResponse {
    let orders = state.orders.read().unwrap();

    match orders.get(&order_id) {
        Some(stored) => (StatusCode::OK, Json(serde_json::to_value(stored).unwrap())).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Order not found"})),
        )
            .into_response(),
    }
}

async fn list_orders(
    State(state): State<Arc<AppState>>,
    Query(query): Query<ListOrdersQuery>,
) -> impl IntoResponse {
    let orders = state.orders.read().unwrap();
    let limit = query.limit.unwrap_or(100);

    let filtered: Vec<&StoredOrder> = orders
        .values()
        .filter(|o| {
            // Filter by status
            if let Some(ref status_str) = query.status {
                let target_status = match status_str.as_str() {
                    "open" => OrderStatus::Open,
                    "filled" => OrderStatus::Filled,
                    "cancelled" => OrderStatus::Cancelled,
                    "expired" => OrderStatus::Expired,
                    _ => return false,
                };
                if o.status != target_status {
                    return false;
                }
            }

            // Filter by chain_id
            if let Some(chain_id) = query.chain_id {
                if o.chain_id != chain_id {
                    return false;
                }
            }

            // Filter by user
            if let Some(ref user_hex) = query.user {
                let user_hex = user_hex.trim_start_matches("0x");
                if let Ok(user_bytes) = hex::decode(user_hex) {
                    if user_bytes.len() == 20 && o.order.user != user_bytes.as_slice() {
                        return false;
                    }
                }
            }

            true
        })
        .take(limit)
        .collect();

    Json(serde_json::json!({
        "orders": filtered,
        "count": filtered.len()
    }))
}

async fn cancel_order(
    State(state): State<Arc<AppState>>,
    Path(order_id): Path<String>,
) -> impl IntoResponse {
    let mut orders = state.orders.write().unwrap();

    match orders.get_mut(&order_id) {
        Some(stored) => {
            if stored.status != OrderStatus::Open {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"error": "Order is not open"})),
                )
                    .into_response();
            }
            stored.status = OrderStatus::Cancelled;
            (StatusCode::OK, Json(serde_json::json!({"status": "cancelled"}))).into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Order not found"})),
        )
            .into_response(),
    }
}

async fn mark_filled(
    State(state): State<Arc<AppState>>,
    Path(order_id): Path<String>,
) -> impl IntoResponse {
    let mut orders = state.orders.write().unwrap();

    match orders.get_mut(&order_id) {
        Some(stored) => {
            if stored.status != OrderStatus::Open {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"error": "Order is not open"})),
                )
                    .into_response();
            }
            stored.status = OrderStatus::Filled;
            (StatusCode::OK, Json(serde_json::json!({"status": "filled"}))).into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "Order not found"})),
        )
            .into_response(),
    }
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({"status": "ok"}))
}

#[tokio::main]
async fn main() {
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("PORT").unwrap_or_else(|_| "3000".to_string());
    let addr = format!("{}:{}", host, port);

    let state = Arc::new(AppState {
        orders: RwLock::new(HashMap::new()),
    });

    let app = Router::new()
        .route("/health", get(health))
        .route("/orders", post(create_order))
        .route("/orders", get(list_orders))
        .route("/orders/{order_id}", get(get_order))
        .route("/orders/{order_id}", delete(cancel_order))
        .route("/orders/{order_id}/fill", post(mark_filled))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();

    println!("Order server running on http://{}", addr);
    println!("Endpoints:");
    println!("  GET  /health              - Health check");
    println!("  POST /orders              - Create new order");
    println!("  GET  /orders              - List orders (query: status, chain_id, user, limit)");
    println!("  GET  /orders/:order_id    - Get order by ID");
    println!("  DELETE /orders/:order_id  - Cancel order");
    println!("  POST /orders/:order_id/fill - Mark order as filled");

    axum::serve(listener, app).await.unwrap();
}
