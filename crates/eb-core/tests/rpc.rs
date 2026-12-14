//! The stdio RPC contract: validation and error codes (validated IPC).

use eb_core::{Engine, rpc};
use serde_json::{Value, json};

const NOW: i64 = 1_800_000_000;

fn call(dir: &std::path::Path, request: &str) -> Value {
    let out = rpc::handle(request.as_bytes(), || Engine::open(dir), NOW);
    serde_json::from_str(&out).expect("response is always JSON")
}

#[test]
fn malformed_requests_never_open_the_data_directory() {
    // g i v e n
    let cases = [
        ("{not json", "parse_error"),
        (r#"{"v":1,"method":"status","extra":1}"#, "invalid_request"),
        (r#"{"v":2,"method":"status"}"#, "unsupported_version"),
    ];
    for (raw, code) in cases {
        // w h e n
        let out = rpc::handle(raw.as_bytes(), || panic!("opened the store for {raw}"), NOW);
        // t h e n
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["error"]["code"], code, "{raw}");
    }
}

#[test]
fn oversized_request_is_rejected() {
    // g i v e n
    let big = format!(
        r#"{{"v":1,"method":"status","params":{{"x":"{}"}}}}"#,
        "a".repeat(rpc::MAX_REQUEST_BYTES)
    );
    // w h e n
    let out = rpc::handle(big.as_bytes(), || panic!("must not open"), NOW);
    // t h e n
    assert!(out.contains("invalid_request"));
}

#[test]
fn unknown_method_and_params_are_errors() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    // w h e n
    let unknown = call(dir.path(), r#"{"v":1,"id":"a","method":"shell.exec"}"#);
    let bad = call(
        dir.path(),
        r#"{"v":1,"id":"b","method":"transform.prepare","params":{"text":"x","rm":true}}"#,
    );
    // t h e n
    assert_eq!(unknown["error"]["code"], "unknown_method");
    assert_eq!(unknown["id"], "a");
    assert_eq!(bad["error"]["code"], "invalid_params");
}

#[test]
fn status_reports_no_telemetry_and_destination_at_019_020() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    // w h e n
    let v = call(dir.path(), r#"{"v":1,"method":"status"}"#);
    let text = call(
        dir.path(),
        r#"{"v":1,"method":"status","params":{"format":"text"}}"#,
    );
    // t h e n
    assert_eq!(v["result"]["telemetry"], json!(false));
    assert_eq!(v["result"]["provider"]["kind"], "host");
    assert_eq!(v["result"]["provider"]["remote"], json!(true));
    assert!(
        text["result"]["text"]
            .as_str()
            .unwrap()
            .contains("Data leaves this device: yes")
    );
}

#[test]
fn two_phase_transform_over_rpc_at_001() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    let prep = call(
        dir.path(),
        r#"{"v":1,"method":"transform.prepare","params":{"text":"Can you explain me how works the `fold` method?","origin":"user"}}"#,
    );
    let pending = prep["result"]["pending"].clone();
    let token = pending["spans"][0]["token"].as_str().unwrap().to_owned();
    let reply = json!({"text": format!("Can you explain how the {token} method works?"), "intent_preserved": true, "confidence": 0.9, "findings": []});
    // w h e n
    let fin = call(
        dir.path(),
        &json!({"v":1,"method":"transform.finish","params":{"pending": pending, "completion": {"ok": true, "text": reply.to_string()}}}).to_string(),
    );
    // t h e n
    assert_eq!(prep["result"]["action"], "complete");
    assert!(
        prep["result"]["request"]["prompt"]
            .as_str()
            .unwrap()
            .contains(&token)
    );
    assert_eq!(fin["result"]["decision"]["kind"], "rewritten");
    assert_eq!(
        fin["result"]["submit"],
        "Can you explain how the `fold` method works?"
    );
}

#[test]
fn delete_requires_the_exact_confirmation() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    // w h e n
    let refused = call(
        dir.path(),
        r#"{"v":1,"method":"data.delete","params":{"confirm":"yes"}}"#,
    );
    let done = call(
        dir.path(),
        r#"{"v":1,"method":"data.delete","params":{"confirm":"delete-all-local-data"}}"#,
    );
    // t h e n
    assert_eq!(refused["error"]["code"], "invalid_params");
    assert_eq!(done["result"]["deleted"], json!(true));
}

#[test]
fn a_core_run_provider_transforms_inside_the_core_at_020() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::open(dir.path()).unwrap();
    e.set("provider", "mock").unwrap();
    drop(e);
    // w h e n
    let v = call(
        dir.path(),
        r#"{"v":1,"method":"transform.prepare","params":{"text":"Please review the deployment checklist before Friday"}}"#,
    );
    // t h e n
    assert_eq!(v["result"]["action"], "done");
    assert_eq!(v["result"]["outcome"]["provider"]["kind"], "mock");
    assert_eq!(v["result"]["outcome"]["provider"]["remote"], json!(false));
}

#[test]
fn deleting_also_removes_exports_at_032() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    call(
        &data,
        r#"{"v":1,"method":"data.export","params":{"to_file":true}}"#,
    );
    // w h e n
    call(
        &data,
        r#"{"v":1,"method":"data.delete","params":{"confirm":"delete-all-local-data"}}"#,
    );
    // t h e n
    assert!(
        !data.exists(),
        "left behind: {:?}",
        std::fs::read_dir(&data).map(|r| r.count())
    );
}

#[test]
fn a_core_run_provider_also_runs_challenges_in_the_core() {
    // g i v e n
    let dir = tempfile::tempdir().unwrap();
    let mut e = Engine::open(dir.path()).unwrap();
    e.set("provider", "mock").unwrap();
    drop(e);
    // w h e n
    let v = call(
        dir.path(),
        r#"{"v":1,"method":"challenge.prepare","params":{"kind":"grammar"}}"#,
    );
    // t h e n
    assert_ne!(v["result"]["action"], "complete", "{v}");
}
