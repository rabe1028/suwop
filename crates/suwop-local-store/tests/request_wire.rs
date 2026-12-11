use suwop_local_store::Request;

mod fixtures {
    pub mod catalog;
}

fn assert_decodes(input: &str, accepted: bool) -> serde_json::Result<()> {
    let previous = serde_json::from_str::<Request>(input);
    assert_eq!(previous.is_ok(), accepted, "{input}: {previous:?}");
    let actual = Request::decode(input);
    assert_eq!(actual.is_ok(), accepted, "{input}: {actual:?}");
    if let (Ok(request), Ok(previous)) = (actual, previous) {
        assert_eq!(
            serde_json::to_vec(&request)?,
            serde_json::to_vec(&previous)?
        );
    }
    Ok(())
}

#[test]
fn request_fields_and_command_tags_keep_their_wire_contract() -> serde_json::Result<()> {
    for (input, accepted) in [
        (r#"{"root":"test","command":{"type":"read"}}"#, true),
        (
            r#"{"command":{"t\u0079pe":"r\u0065ad"},"root":"test"}"#,
            true,
        ),
        (r#"{"command":{"type":"read"}}"#, false),
        (r#"{"root":"test"}"#, false),
        (r#"{"root":"test","command":{}}"#, false),
        (r#"{"root":"test","command":null}"#, false),
        (r#"{"root":"test","command":{"type":"Read"}}"#, false),
        (r#"{"root":"test","command":{"type":{"read":null}}}"#, false),
        (r#"{"root":"test","command":{"type":0}}"#, false),
        (
            r#"{"root":"test","root":"test","command":{"type":"read"}}"#,
            false,
        ),
        (
            r#"{"root":"test","command":{"type":"read"},"command":{"type":"read"}}"#,
            false,
        ),
        (
            r#"{"root":"test","command":{"type":"read","t\u0079pe":"read"}}"#,
            false,
        ),
        (
            r#"{"root":"test","extra":{"ignored":[null,1]},"command":{"type":"read"}}"#,
            true,
        ),
        (r#"{"root":"test","command":{"type":"read"}} null"#, false),
    ] {
        assert_decodes(input, accepted)?;
    }
    Ok(())
}

#[test]
fn all_map_commands_match_the_previous_decoder_and_ignore_unknown_fields() -> serde_json::Result<()>
{
    let model = serde_json::to_string(&fixtures::catalog::model())?;
    let budget = r#"{"workingBytes":1,"cacheBytes":1,"maxBatchRows":1}"#;
    let state = fixtures::catalog::state(1);
    let asset = serde_json::to_string(&state.snapshots[0].assets[0])?;

    for (kind, fields) in [
        ("selectedInference", ""),
        ("compatibleInferenceStatuses", ""),
        ("read", ""),
        ("readVersioned", ""),
        ("status", ""),
        ("prune", ""),
        ("selectInference", r#","dimensions":4"#),
        ("inferenceSpec", r#","dimensions":4"#),
        ("configureInference", r#","dimensions":4,"budget":1"#),
        ("setInferenceBudget", r#","modelKey":"model","budget":1"#),
        ("inferenceStatus", r#","modelKey":"model""#),
        (
            "failInferenceJob",
            r#","modelKey":"model","jobId":"job","reason":"reason""#,
        ),
        (
            "skipFailedInference",
            r#","modelKey":"model","jobId":"job","budget":1"#,
        ),
        ("pauseInference", r#","modelKey":"model""#),
        (
            "admitInference",
            r#","modelKey":"model","resident":0,"available":1,"loaded":false,"pressure":false,"query":false"#,
        ),
        (
            "projectEmbedding",
            r#","vector":[1.25,-2,0.33333333333333333],"dimensions":3"#,
        ),
        ("queryTokens", r#","text":"text""#),
        ("imageTokens", r#","softTokens":3"#),
        (
            "validateEmbeddingInput",
            &format!(r#","expected":{asset},"fresh":{asset}"#),
        ),
        ("pause", r#","modelKey":"model""#),
        ("resume", r#","modelKey":"model""#),
        ("pending", r#","modelKey":"model","limit":1"#),
        (
            "submit",
            r#","modelKey":"model","embeddings":[{"jobId":"job","vector":[-0.0]}]"#,
        ),
        (
            "skip",
            r#","modelKey":"model","jobId":"job","reason":"reason""#,
        ),
        ("search", r#","modelKey":"model","vector":[1],"limit":1"#),
        (
            "persist",
            r#","state":{"schemaVersion":1,"appleScope":"test","unknown":null}"#,
        ),
        (
            "persistIfCurrent",
            r#","revision":"0","state":{"schemaVersion":1,"appleScope":"test"}"#,
        ),
        (
            "register",
            &format!(r#","model":{model},"budget":{budget}"#),
        ),
        (
            "rebuild",
            &format!(r#","modelKey":"model","budget":{budget}"#),
        ),
    ] {
        assert_decodes(
            &format!(
                r#"{{"root":"test","command":{{"extra":{{"ignored":[null,1]}}{fields},"type":"{kind}"}}}}"#
            ),
            true,
        )?;
    }
    Ok(())
}

#[test]
fn command_payloads_reject_invalid_or_duplicate_known_fields() -> serde_json::Result<()> {
    for command in [
        r#""type":"persist""#,
        r#""type":"persist","state":{}"#,
        r#""type":"persistIfCurrent","state":{"schemaVersion":1,"appleScope":"test"}"#,
        r#""type":"persist","state":{"schemaVersion":1,"schemaVersion":1,"appleScope":"test"}"#,
        r#""type":"persist","state":{"schemaVersion":1,"appleScope":"test"},"state":{"schemaVersion":1,"appleScope":"test"}"#,
        r#""type":"selectInference""#,
        r#""type":"selectInference","dimensions":4,"dimensions":4"#,
        r#""type":"selectInference","dimensions":4.0"#,
        r#""type":"pauseInference","modelKey":"model","reason":null,"reason":null"#,
    ] {
        assert_decodes(
            &format!(r#"{{"root":"test","command":{{{command}}}}}"#),
            false,
        )?;
    }
    Ok(())
}

#[test]
fn nested_unit_variants_decode_from_a_string_or_a_null_payload() -> serde_json::Result<()> {
    let mut state = serde_json::to_value(fixtures::catalog::state(1))?;
    for provider in [
        serde_json::json!("apple"),
        serde_json::json!({"apple": null}),
    ] {
        state["snapshots"][0]["assets"][0]["key"]["provider"] = provider;
        assert_decodes(
            &format!(r#"{{"root":"test","command":{{"type":"persist","state":{state}}}}}"#),
            true,
        )?;
    }
    Ok(())
}

#[test]
fn an_import_journal_still_rejects_unknown_fields() -> serde_json::Result<()> {
    let mut journal = serde_json::json!({
        "id": "import",
        "stagingOperation": "staging",
        "createdAt": 0,
        "purpose": "external",
        "destination": "apple",
        "destinationScope": "test",
        "sourceKeys": [],
        "item": {"id": "item", "resources": [], "metadata": {"favorite": false}},
        "phase": "prepared",
        "destinationKeys": []
    });
    let request = |journal: &serde_json::Value| {
        format!(
            r#"{{"root":"test","command":{{"type":"persist","state":{{"schemaVersion":1,"appleScope":"test","externalImports":[{journal}]}}}}}}"#
        )
    };
    assert_decodes(&request(&journal), true)?;
    journal["extra"] = serde_json::Value::Null;
    assert_decodes(&request(&journal), false)
}

#[test]
fn large_persist_decodes_to_the_previous_request_value() -> serde_json::Result<()> {
    let input = serde_json::to_string(&Request {
        root: "test".into(),
        command: suwop_local_store::Command::Persist {
            state: Box::new(fixtures::catalog::state(100_000)),
        },
    })?;
    assert!(input.len() > 16 * 1024 * 1024);
    let previous: Request = serde_json::from_str(&input)?;
    assert_eq!(
        serde_json::to_vec(&Request::decode(&input)?)?,
        serde_json::to_vec(&previous)?
    );
    Ok(())
}
