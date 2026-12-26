//! Opt-in, offline data for visually comparing the editor with the handoff.
use gpui::{Context, Window};

use crate::{payload::Payload, workspace::Workspace};

pub const URL: &str = "{{base_url}}/v1/orders/preview";

pub fn cases(window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Payload> {
    let standard = serde_json::json!({
        "customer_id": "cus_4821",
        "currency": "USD",
        "items": [
            { "sku": "TS-BLK-M", "quantity": 2 },
            { "sku": "HD-GRY-L", "quantity": 1 }
        ],
        "shipping": { "country": "US", "express": false }
    });
    let mut coupon = standard.clone();
    coupon["coupon"] = "SAVE20".into();
    let mut empty = standard.clone();
    empty["items"] = serde_json::json!([]);
    let mut cases = [
        ("Standard", standard),
        ("With coupon", coupon),
        ("Empty cart", empty),
    ]
    .into_iter()
    .map(|(name, body)| Payload::new(name, format!("{body:#}"), window, cx))
    .collect::<Vec<_>>();
    let body = include_str!("../assets/preview-order.json").trim_end();
    cases[1].set_response(
        packet_services::Reply {
            captures: Default::default(),
            status: "200 OK".into(),
            elapsed_ms: 184,
            media_type: "application/json".into(),
            data: body.as_bytes().to_vec(),
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("set-cookie".into(), "region=west; Path=/".into()),
            ],
        },
        false,
        window,
        cx,
    );
    cases
}
