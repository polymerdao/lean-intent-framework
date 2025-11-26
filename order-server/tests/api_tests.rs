//! Integration tests for the order-server API

use reqwest::Client;
use serde_json::{json, Value};
use std::process::{Child, Command};
use std::time::Duration;

struct TestServer {
    child: Child,
    base_url: String,
}

impl TestServer {
    async fn start() -> Self {
        let port = 3333 + rand::random::<u16>() % 1000;
        let base_url = format!("http://127.0.0.1:{}", port);

        let child = Command::new("cargo")
            .args(["run", "--release"])
            .env("PORT", port.to_string())
            .env("HOST", "127.0.0.1")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .spawn()
            .expect("Failed to start server");

        // Wait for server to be ready
        let client = Client::new();
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if client.get(format!("{}/health", base_url)).send().await.is_ok() {
                break;
            }
        }

        Self { child, base_url }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn sample_order() -> Value {
    // Create byte arrays as JSON arrays
    let user: Vec<u8> = vec![0x11; 20];
    let nonce: Vec<u8> = vec![0; 32];
    let input_oracle: Vec<u8> = vec![0x22; 20];
    let zeros_32: Vec<u8> = vec![0; 32];
    let escrow_address: Vec<u8> = vec![0x33; 20];

    json!({
        "order": {
            "user": user,
            "nonce": nonce,
            "origin_chain_id": 11155111u64,
            "expires": 1700000000u32,
            "fill_deadline": 1699999000u32,
            "input_oracle": input_oracle,
            "inputs": [{
                "token": zeros_32,
                "amount": zeros_32
            }],
            "outputs": [{
                "oracle": zeros_32,
                "settler": zeros_32,
                "chain_id": 84532u64,
                "token": zeros_32,
                "amount": zeros_32,
                "recipient": zeros_32,
                "callback_data": [],
                "context": []
            }]
        },
        "chain_id": 11155111u64,
        "escrow_address": escrow_address
    })
}

fn sample_order_with_nonce(nonce_val: u8) -> Value {
    let user: Vec<u8> = vec![0x11; 20];
    let mut nonce: Vec<u8> = vec![0; 32];
    nonce[0] = nonce_val;
    let input_oracle: Vec<u8> = vec![0x22; 20];
    let zeros_32: Vec<u8> = vec![0; 32];
    let escrow_address: Vec<u8> = vec![0x33; 20];

    json!({
        "order": {
            "user": user,
            "nonce": nonce,
            "origin_chain_id": 11155111u64,
            "expires": 1700000000u32,
            "fill_deadline": 1699999000u32,
            "input_oracle": input_oracle,
            "inputs": [{
                "token": zeros_32,
                "amount": zeros_32
            }],
            "outputs": [{
                "oracle": zeros_32,
                "settler": zeros_32,
                "chain_id": 84532u64,
                "token": zeros_32,
                "amount": zeros_32,
                "recipient": zeros_32,
                "callback_data": [],
                "context": []
            }]
        },
        "chain_id": 11155111u64,
        "escrow_address": escrow_address
    })
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_health_endpoint() {
    let server = TestServer::start().await;
    let client = Client::new();

    let resp = client
        .get(format!("{}/health", server.base_url))
        .send()
        .await
        .expect("Failed to send request");

    assert!(resp.status().is_success());
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_create_and_get_order() {
    let server = TestServer::start().await;
    let client = Client::new();

    // Create order
    let create_resp = client
        .post(format!("{}/orders", server.base_url))
        .json(&sample_order())
        .send()
        .await
        .expect("Failed to create order");

    assert_eq!(create_resp.status(), 201);
    let created: Value = create_resp.json().await.unwrap();
    let order_id = created["order_id"].as_str().unwrap();
    assert!(order_id.starts_with("0x"));

    // Get order by ID
    let get_resp = client
        .get(format!("{}/orders/{}", server.base_url, order_id))
        .send()
        .await
        .expect("Failed to get order");

    assert!(get_resp.status().is_success());
    let order: Value = get_resp.json().await.unwrap();
    assert_eq!(order["order_id"], order_id);
    assert_eq!(order["status"], "open");
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_list_orders() {
    let server = TestServer::start().await;
    let client = Client::new();

    // Create two orders with different nonces
    let order1 = sample_order_with_nonce(1);
    let order2 = sample_order_with_nonce(2);

    client
        .post(format!("{}/orders", server.base_url))
        .json(&order1)
        .send()
        .await
        .unwrap();

    client
        .post(format!("{}/orders", server.base_url))
        .json(&order2)
        .send()
        .await
        .unwrap();

    // List all orders
    let list_resp = client
        .get(format!("{}/orders", server.base_url))
        .send()
        .await
        .unwrap();

    assert!(list_resp.status().is_success());
    let list: Value = list_resp.json().await.unwrap();
    assert_eq!(list["count"], 2);
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_list_orders_with_filters() {
    let server = TestServer::start().await;
    let client = Client::new();

    // Create order
    let create_resp = client
        .post(format!("{}/orders", server.base_url))
        .json(&sample_order())
        .send()
        .await
        .unwrap();
    let created: Value = create_resp.json().await.unwrap();
    let order_id = created["order_id"].as_str().unwrap();

    // Filter by status=open
    let list_resp = client
        .get(format!("{}/orders?status=open", server.base_url))
        .send()
        .await
        .unwrap();
    let list: Value = list_resp.json().await.unwrap();
    assert_eq!(list["count"], 1);

    // Filter by chain_id
    let list_resp = client
        .get(format!("{}/orders?chain_id=11155111", server.base_url))
        .send()
        .await
        .unwrap();
    let list: Value = list_resp.json().await.unwrap();
    assert_eq!(list["count"], 1);

    // Filter by non-existent chain_id
    let list_resp = client
        .get(format!("{}/orders?chain_id=999999", server.base_url))
        .send()
        .await
        .unwrap();
    let list: Value = list_resp.json().await.unwrap();
    assert_eq!(list["count"], 0);

    // Cancel the order
    client
        .delete(format!("{}/orders/{}", server.base_url, order_id))
        .send()
        .await
        .unwrap();

    // Filter by status=cancelled
    let list_resp = client
        .get(format!("{}/orders?status=cancelled", server.base_url))
        .send()
        .await
        .unwrap();
    let list: Value = list_resp.json().await.unwrap();
    assert_eq!(list["count"], 1);
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_cancel_order() {
    let server = TestServer::start().await;
    let client = Client::new();

    // Create order
    let create_resp = client
        .post(format!("{}/orders", server.base_url))
        .json(&sample_order())
        .send()
        .await
        .unwrap();
    let created: Value = create_resp.json().await.unwrap();
    let order_id = created["order_id"].as_str().unwrap();

    // Cancel order
    let cancel_resp = client
        .delete(format!("{}/orders/{}", server.base_url, order_id))
        .send()
        .await
        .unwrap();

    assert!(cancel_resp.status().is_success());
    let cancel_result: Value = cancel_resp.json().await.unwrap();
    assert_eq!(cancel_result["status"], "cancelled");

    // Verify status changed
    let get_resp = client
        .get(format!("{}/orders/{}", server.base_url, order_id))
        .send()
        .await
        .unwrap();
    let order: Value = get_resp.json().await.unwrap();
    assert_eq!(order["status"], "cancelled");

    // Cannot cancel again
    let cancel_again = client
        .delete(format!("{}/orders/{}", server.base_url, order_id))
        .send()
        .await
        .unwrap();
    assert_eq!(cancel_again.status(), 400);
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_mark_filled() {
    let server = TestServer::start().await;
    let client = Client::new();

    // Create order
    let create_resp = client
        .post(format!("{}/orders", server.base_url))
        .json(&sample_order())
        .send()
        .await
        .unwrap();
    let created: Value = create_resp.json().await.unwrap();
    let order_id = created["order_id"].as_str().unwrap();

    // Mark as filled
    let fill_resp = client
        .post(format!("{}/orders/{}/fill", server.base_url, order_id))
        .send()
        .await
        .unwrap();

    assert!(fill_resp.status().is_success());

    // Verify status changed
    let get_resp = client
        .get(format!("{}/orders/{}", server.base_url, order_id))
        .send()
        .await
        .unwrap();
    let order: Value = get_resp.json().await.unwrap();
    assert_eq!(order["status"], "filled");
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_duplicate_order_rejected() {
    let server = TestServer::start().await;
    let client = Client::new();

    let order = sample_order();

    // Create first order
    let resp1 = client
        .post(format!("{}/orders", server.base_url))
        .json(&order)
        .send()
        .await
        .unwrap();
    assert_eq!(resp1.status(), 201);

    // Try to create duplicate
    let resp2 = client
        .post(format!("{}/orders", server.base_url))
        .json(&order)
        .send()
        .await
        .unwrap();
    assert_eq!(resp2.status(), 409); // Conflict
}

#[tokio::test]
#[ignore = "requires running server"]
async fn test_get_nonexistent_order() {
    let server = TestServer::start().await;
    let client = Client::new();

    let resp = client
        .get(format!(
            "{}/orders/0x{}",
            server.base_url,
            "ab".repeat(32)
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 404);
}
