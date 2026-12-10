use elmo::submission::{JobState, LoadReply, SendReply, load_body};

#[test]
fn load_replies_distinguish_an_invalid_link_from_a_new_batch() {
    assert_eq!(
        LoadReply::parse(r#"{"valid": false}"#).unwrap(),
        LoadReply::Invalid
    );
    let LoadReply::Valid(batch) = LoadReply::parse(
        r#"{"valid":true,"batch":"mapp_batch_00300","declared_tubes":null,"can_send":true,
            "sheet":null,"sheet_name":null,"labels":null,"job":null}"#,
    )
    .unwrap() else {
        panic!("expected a valid batch");
    };
    assert_eq!(batch.batch, "mapp_batch_00300");
    assert_eq!(batch.declared_tubes, None);
    assert!(batch.can_send);
    assert_eq!(batch.sheet, None);
    assert_eq!(batch.sheet_name, None);
    assert_eq!(batch.labels, None);
    assert_eq!(batch.job, None);
    assert_eq!(batch.registered_count(), 0);
    assert_eq!(batch.finished_job(12), None);
}

#[test]
fn load_retains_the_registered_sheet_and_only_counts_sample_lines() {
    let LoadReply::Valid(batch) = LoadReply::parse(
        r#"{"valid":true,"batch":"mapp_batch_00300","declared_tubes":24,"can_send":false,
            "sheet":"sample_label\nT01\nT02\n","sheet_name":"sample-sheet.tsv",
            "labels":"sample_label\tmapp_sample_identifier\r\nT01\tmapp_sample_0001234\r\nT02\tmapp_sample_0001235\r\n",
            "job":{"job_id":12,"state":"done","lines":[]}}"#,
    )
    .unwrap() else {
        panic!("expected a valid batch");
    };
    assert_eq!(batch.declared_tubes, Some(24));
    assert!(!batch.can_send);
    assert_eq!(batch.sheet.as_deref(), Some("sample_label\nT01\nT02\n"));
    assert_eq!(batch.sheet_name.as_deref(), Some("sample-sheet.tsv"));
    assert_eq!(batch.registered_count(), 2);
    assert_eq!(batch.labels_filename(), "mapp_batch_00300_labels.tsv");
    assert_eq!(batch.sheet_filename(), "mapp_batch_00300_sample_sheet.tsv");
}

#[test]
fn only_the_sent_job_can_finish_polling() {
    for (state, expected, terminal) in [
        ("waiting", JobState::Waiting, false),
        ("running", JobState::Running, false),
        ("done", JobState::Done, true),
        ("refused", JobState::Refused, true),
        ("failed", JobState::Failed, true),
    ] {
        let lines = if matches!(state, "refused" | "failed") {
            vec!["row 3, column material: choose a material"]
        } else {
            Vec::new()
        };
        let reply = serde_json::json!({
            "valid": true, "batch": "mapp_batch_00300", "declared_tubes": 24,
            "can_send": terminal, "sheet": null, "sheet_name": null, "labels": null,
            "job": {"job_id": 12, "state": state, "lines": lines},
        });
        let LoadReply::Valid(batch) = LoadReply::parse(&reply.to_string()).unwrap() else {
            panic!("expected a valid batch");
        };
        let job = batch.job.as_ref().unwrap();
        assert_eq!(job.job_id, 12);
        assert_eq!(job.state, expected);
        assert_eq!(job.lines, lines);
        assert_eq!(batch.finished_job(11), None);
        assert_eq!(batch.finished_job(13), None);
        assert_eq!(batch.finished_job(12), terminal.then_some(job));
    }
}

#[test]
fn send_replies_retain_the_assigned_job_and_each_refusal_message() {
    assert_eq!(
        SendReply::parse(r#"{"accepted":true,"job_id":13}"#).unwrap(),
        SendReply::Accepted { job_id: 13 }
    );
    for reason in [
        "This link is not valid.",
        "The laboratory work on this batch has started, so the sheet can no longer change. Contact MAPP for a correction.",
        "A sheet of this batch is already being checked.",
        "The sheet is empty.",
    ] {
        let reply = serde_json::json!({"accepted": false, "reason": reason});
        assert_eq!(
            SendReply::parse(&reply.to_string()).unwrap(),
            SendReply::Refused {
                reason: reason.into()
            }
        );
    }
}

#[test]
fn malformed_replies_do_not_look_like_contract_outcomes() {
    assert!(LoadReply::parse(r#"{"valid":"false"}"#).is_err());
    assert!(LoadReply::parse(r#"{"valid":true}"#).is_err());
    assert!(SendReply::parse(r#"{"accepted":false,"job_id":13}"#).is_err());
    assert!(SendReply::parse(r#"{"accepted":true,"reason":"The sheet is empty."}"#).is_err());
}

#[test]
fn load_encodes_the_token_as_a_single_form_field() {
    assert_eq!(load_body("a+b&c=d /?"), "token=a%2Bb%26c%3Dd%20%2F%3F");
}
