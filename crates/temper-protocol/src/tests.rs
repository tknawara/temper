use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const BINARY: &[u8] = include_bytes!("../../../catalog/packs/binary-cli/0.2.0/pack.json");
const GIT: &[u8] = include_bytes!("../../../catalog/packs/git-loose-objects/0.2.0/pack.json");
type TestResult<E = Box<dyn std::error::Error>> = std::result::Result<(), E>;

fn envelope() -> std::result::Result<(Manifest, Request, Value), Box<dyn std::error::Error>> {
    let manifest = parse_manifest(BINARY)?;
    let stage = &manifest.stages[0];
    let request = Request {
        schema_version: 1,
        run_id: "protocol-test".parse()?,
        pack_digest: format!("sha256:{}", "a".repeat(64)).parse()?,
        candidate_digest: format!("sha256:{}", "b".repeat(64)).parse()?,
        stage_ids: vec![stage.id.clone()],
        test_ids: stage.tests.clone(),
        candidate_argv: vec!["candidate".into()],
        run_dir: "/tmp/run".into(),
    };
    let value = json!({
        "schema_version":1,"run_id":request.run_id,"pack_digest":request.pack_digest,
        "candidate_digest":request.candidate_digest,"stage_ids":request.stage_ids,
        "status":"pass","duration_ms":0,
        "tests":stage.tests.iter().map(|id| json!({"id":id,"stage_id":stage.id,"status":"pass","message":"","diagnostics":[]})).collect::<Vec<_>>()
    });
    Ok((manifest, request, value))
}
fn diagnostic() -> Value {
    json!({"code":"temper::test::bytes","severity":"error","title":"Wrong bytes","explanation":"Expected the original bytes",
        "sources":[{"id":"actual","name":"stdout","encoding":"utf8","content":"é","sha256":hex::encode(Sha256::digest("é".as_bytes()))}],
        "labels":[{"source_id":"actual","start":0,"end":2,"role":"primary","message":"Observed output"}],
        "help":["Compare the output bytes"],"lesson":{"stage_id":"s01","anchor":"contract"}})
}

#[test]
fn supplied_manifests_parse() -> TestResult {
    parse_manifest(BINARY)?;
    parse_manifest(GIT)?;
    Ok(())
}

#[test]
fn duplicate_keys_and_unknown_fields_fail() -> TestResult {
    assert!(parse_json::<Value>(br#"{"outer":{"key":1,"key":2}}"#, 100).is_err());
    let mut manifest: Value = serde_json::from_slice(BINARY)?;
    manifest["tester"]["extra"] = json!(true);
    assert!(parse_manifest(&serde_json::to_vec(&manifest)?).is_err());
    assert!(parse_manifest(&vec![b' '; MAX_MANIFEST_BYTES + 1]).is_err());
    Ok(())
}

#[test]
fn manifest_rejects_semantic_adversaries() -> TestResult {
    let original: Value = serde_json::from_slice(BINARY)?;
    for (pointer, value) in [
        ("/schema_version", json!(2)),
        ("/version", json!("01.2.3")),
        ("/sources", json!("../outside")),
        ("/sources", json!("a\\b")),
        ("/profiles/python/build", json!(["{unknown}/tool"])),
        ("/profiles/python/run", json!(["{artifact"])),
        ("/stages/1/requires", json!([])),
        ("/stages/0/minutes", json!(null)),
        ("/stages/0/tests", json!(["duplicate", "duplicate"])),
        ("/mutants/0/kill_tests", json!(["frame-basic"])),
    ] {
        let mut changed = original.clone();
        *changed
            .pointer_mut(pointer)
            .ok_or("missing fixture pointer")? = value;
        assert!(
            parse_manifest(&serde_json::to_vec(&changed)?).is_err(),
            "{pointer}"
        );
    }
    Ok(())
}

#[test]
fn exact_identity_coverage_and_overall_are_required() -> TestResult {
    let (manifest, request, original) = envelope()?;
    parse_result(&serde_json::to_vec(&original)?, &request, &manifest)?;
    for (pointer, replacement) in [
        ("/schema_version", json!(2)),
        ("/run_id", json!("different-run")),
        ("/pack_digest", json!(format!("sha256:{}", "c".repeat(64)))),
        (
            "/candidate_digest",
            json!(format!("sha256:{}", "d".repeat(64))),
        ),
        ("/stage_ids", json!(["s02"])),
        ("/status", json!("fail")),
        ("/tests/0/id", json!("unknown-test")),
        ("/tests/0/stage_id", json!("s02")),
        ("/tests/0/status", json!("fail")),
        ("/duration_ms", json!(-1)),
    ] {
        let mut value = original.clone();
        *value
            .pointer_mut(pointer)
            .ok_or("missing fixture pointer")? = replacement;
        assert!(
            parse_result(&serde_json::to_vec(&value)?, &request, &manifest).is_err(),
            "{pointer}"
        );
    }
    let mut duplicate = original.clone();
    duplicate["tests"][1] = duplicate["tests"][0].clone();
    assert!(parse_result(&serde_json::to_vec(&duplicate)?, &request, &manifest).is_err());
    let mut empty = request.clone();
    empty.test_ids.clear();
    assert!(parse_result(&serde_json::to_vec(&original)?, &empty, &manifest).is_err());
    assert!(parse_result(&vec![b' '; MAX_RESULT_BYTES + 1], &request, &manifest).is_err());
    Ok(())
}

#[test]
fn diagnostics_enforce_binary_unicode_and_eof_spans() -> TestResult {
    let stage = "s01".parse()?;
    let original = diagnostic();
    validate_diagnostic(&serde_json::from_value(original.clone())?, &stage)?;
    for (pointer, replacement) in [
        ("/labels/0/start", json!(1)),
        ("/labels/0/end", json!(3)),
        ("/labels/0/source_id", json!("missing")),
        ("/labels/0/role", json!("secondary")),
        ("/sources/0/sha256", json!("a".repeat(64))),
        ("/help", json!([])),
        ("/lesson/stage_id", json!("s02")),
        ("/lesson/anchor", json!("bad#anchor")),
        (
            "/sources/0/content",
            json!("x".repeat(MAX_EVIDENCE_BYTES + 1)),
        ),
    ] {
        let mut value = original.clone();
        *value
            .pointer_mut(pointer)
            .ok_or("missing fixture pointer")? = replacement;
        assert!(
            validate_diagnostic(&serde_json::from_value(value)?, &stage).is_err(),
            "{pointer}"
        );
    }
    let mut eof = original.clone();
    eof["labels"][0]["start"] = json!(2);
    validate_diagnostic(&serde_json::from_value(eof)?, &stage)?;
    let mut binary = original.clone();
    binary["sources"][0]["encoding"] = json!("base64");
    binary["sources"][0]["content"] = json!("AP8=");
    binary["sources"][0]["sha256"] = json!(hex::encode(Sha256::digest([0u8, 255])));
    validate_diagnostic(&serde_json::from_value(binary.clone())?, &stage)?;
    binary["sources"][0]["content"] = json!("AP8=\n");
    assert!(validate_diagnostic(&serde_json::from_value(binary)?, &stage).is_err());
    let mut duplicate = original;
    duplicate["sources"]
        .as_array_mut()
        .ok_or("sources")?
        .push(diagnostic()["sources"][0].clone());
    assert!(validate_diagnostic(&serde_json::from_value(duplicate)?, &stage).is_err());
    Ok(())
}

#[test]
fn valid_failure_is_not_a_pass() -> TestResult {
    let (manifest, request, mut value) = envelope()?;
    value["status"] = json!("fail");
    value["tests"][0]["status"] = json!("fail");
    value["tests"][0]["diagnostics"] = json!([diagnostic()]);
    let result = parse_result(&serde_json::to_vec(&value)?, &request, &manifest)?;
    assert_eq!(result.status, Status::Fail);
    Ok(())
}

#[test]
fn evidence_aggregate_and_schema_boundaries_are_enforced() -> TestResult {
    let (manifest, request, mut value) = envelope()?;
    let content = "x".repeat(MAX_EVIDENCE_BYTES);
    let digest = hex::encode(Sha256::digest(content.as_bytes()));
    let mut large = diagnostic();
    large["sources"] = json!(
        (0..16)
            .map(|index| json!({
                "id":format!("source-{index}"),"name":"excerpt","encoding":"utf8",
                "content":content,"sha256":digest
            }))
            .collect::<Vec<_>>()
    );
    large["labels"][0]["source_id"] = json!("source-0");
    validate_diagnostic(&serde_json::from_value(large.clone())?, &"s01".parse()?)?;
    value["tests"][0]["diagnostics"] = json!([
        large.clone(),
        large.clone(),
        large.clone(),
        large.clone(),
        large
    ]);
    assert!(parse_result(&serde_json::to_vec(&value)?, &request, &manifest).is_err());
    for (pointer, replacement) in [
        ("/labels/0/start", json!(-1)),
        ("/labels/0/end", json!(1.5)),
        ("/severity", json!("fatal")),
        ("/sources/0/encoding", json!("hex")),
    ] {
        let mut invalid = diagnostic();
        *invalid.pointer_mut(pointer).ok_or("fixture pointer")? = replacement;
        assert!(serde_json::from_value::<Diagnostic>(invalid).is_err());
    }
    Ok(())
}
