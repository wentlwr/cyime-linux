use crate::EngineHost;
use cyime_ipc::ControlHandler;
use cyime_protocol::*;
use serde_json::json;

fn host() -> (tempfile::TempDir, EngineHost) {
    let root = tempfile::tempdir().unwrap();
    let host = EngineHost::new_fixture_speech(XdgPaths::under(root.path()), true);
    (root, host)
}

fn start(host: &mut EngineHost) -> ControlResult<ControlSuccess> {
    host.handle(ControlRequest::DictationStart {
        mode: SpeechMode::Dictation,
        language: None,
    })
    .into_result()
}

#[test]
fn disabling_speech_cancels_and_blocks_dictation() {
    let (_root, mut host) = host();
    let ControlSuccess::DictationStarted(s) = start(&mut host).unwrap() else {
        panic!()
    };
    host.handle(ControlRequest::PatchConfig {
        patch: json!({"speech.enabled":false}),
    })
    .into_result()
    .unwrap();
    assert!(start(&mut host).is_err());
    let ControlSuccess::DictationEvents { events } = host
        .handle(ControlRequest::DictationPoll {
            session_id: s.session_id,
        })
        .into_result()
        .unwrap()
    else {
        panic!()
    };
    assert!(events.iter().any(|e| matches!(
        e,
        SpeechEvent::SessionState {
            state: SpeechSessionState::Cancelled,
            ..
        }
    )));
}

#[test]
fn configured_recording_limit_and_partial_policy() {
    let (_root, mut host) = host();
    host.handle(ControlRequest::PatchConfig {
        patch: json!({"speech.max_seconds":5,"speech.partial_results":false}),
    })
    .into_result()
    .unwrap();
    let ControlSuccess::DictationStarted(s) = start(&mut host).unwrap() else {
        panic!()
    };
    let ControlSuccess::DictationEvents { events } = host
        .handle(ControlRequest::DictationChunk {
            session_id: s.session_id,
            pcm_s16le_b64: encode_pcm(&vec![1200; 6 * 16000]),
        })
        .into_result()
        .unwrap()
    else {
        panic!()
    };
    assert!(events.iter().any(|e| matches!(
        e,
        SpeechEvent::Final {
            duration_ms: 5000,
            ..
        }
    )));
    assert!(!events
        .iter()
        .any(|e| matches!(e, SpeechEvent::Partial { .. })));
}

#[test]
fn invalid_settings_never_reach_disk_or_engine() {
    let (_root, mut host) = host();
    for patch in [
        json!({"schema":"my_other_schema"}),
        json!({"speech.sample_rate":44100}),
        json!({"speech.channels":2}),
    ] {
        assert!(
            host.handle(ControlRequest::PatchConfig {
                patch: patch.clone()
            })
            .into_result()
            .is_err(),
            "{patch}"
        );
        assert!(!host.paths().config_file().exists());
    }
    host.handle(ControlRequest::PatchConfig {
        patch: json!({"page_size":4}),
    })
    .into_result()
    .unwrap();
    let ControlSuccess::Config(c) = host
        .handle(ControlRequest::GetConfig)
        .into_result()
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(c.page_size, 4);
    assert_eq!(
        cyime_config::ConfigStore::load_from_path(&host.paths().config_file()).unwrap(),
        c
    );
}
