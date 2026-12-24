//! Standalone speech worker binary: reads framed `SpeechWire` requests on stdin and writes
//! framed `SpeechEvent` frames to stdout.

use std::io::{self, BufReader, BufWriter};
use std::process::ExitCode;

use cyime_media_speech::{
    run_worker, AsrBackend, FixtureBackend, SessionConfig, SherpaBackend,
};
use cyime_protocol::SpeechModelConfig;

enum AnyBackend {
    Fixture(FixtureBackend),
    Sherpa(SherpaBackend),
}

impl AnyBackend {
    fn new(name: &str) -> Result<Self, String> {
        match name {
            "fixture" => Ok(AnyBackend::Fixture(FixtureBackend::new())),
            "sherpa" => Ok(AnyBackend::Sherpa(SherpaBackend::new())),
            other => Err(format!(
                "unknown backend `{other}` (expected `fixture` or `sherpa`)"
            )),
        }
    }
}

impl AsrBackend for AnyBackend {
    fn name(&self) -> &str {
        match self {
            AnyBackend::Fixture(b) => b.name(),
            AnyBackend::Sherpa(b) => b.name(),
        }
    }

    fn load(&mut self, config: &SpeechModelConfig) -> Result<(), cyime_media_speech::BackendError> {
        match self {
            AnyBackend::Fixture(b) => b.load(config),
            AnyBackend::Sherpa(b) => b.load(config),
        }
    }

    fn unload(&mut self) {
        match self {
            AnyBackend::Fixture(b) => b.unload(),
            AnyBackend::Sherpa(b) => b.unload(),
        }
    }

    fn begin_session(
        &mut self,
        config: &SessionConfig,
    ) -> Result<(), cyime_media_speech::BackendError> {
        match self {
            AnyBackend::Fixture(b) => b.begin_session(config),
            AnyBackend::Sherpa(b) => b.begin_session(config),
        }
    }

    fn feed(
        &mut self,
        session_id: u64,
        samples: &[i16],
    ) -> Result<(), cyime_media_speech::BackendError> {
        match self {
            AnyBackend::Fixture(b) => b.feed(session_id, samples),
            AnyBackend::Sherpa(b) => b.feed(session_id, samples),
        }
    }

    fn partial(&mut self, session_id: u64) -> Option<String> {
        match self {
            AnyBackend::Fixture(b) => b.partial(session_id),
            AnyBackend::Sherpa(b) => b.partial(session_id),
        }
    }

    fn finish(&mut self, session_id: u64) -> Result<String, cyime_media_speech::BackendError> {
        match self {
            AnyBackend::Fixture(b) => b.finish(session_id),
            AnyBackend::Sherpa(b) => b.finish(session_id),
        }
    }

    fn cancel(&mut self, session_id: u64) {
        match self {
            AnyBackend::Fixture(b) => b.cancel(session_id),
            AnyBackend::Sherpa(b) => b.cancel(session_id),
        }
    }
}

fn usage() -> &'static str {
    "Usage: cyime-speech-worker [--backend fixture|sherpa]\n\
     Reads framed SpeechRequest messages from stdin and writes SpeechEvent messages to stdout.\n\
     The default backend comes from CYIME_SPEECH_BACKEND, or `sherpa` when built with the\n\
     `sherpa` feature and `fixture` otherwise."
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut backend_name = std::env::var("CYIME_SPEECH_BACKEND")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            if cfg!(feature = "sherpa") {
                "sherpa".to_string()
            } else {
                "fixture".to_string()
            }
        });

    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--backend" => {
                index += 1;
                match args.get(index) {
                    Some(value) => backend_name = value.clone(),
                    None => {
                        eprintln!("cyime-speech-worker: --backend requires a value");
                        return ExitCode::from(2);
                    }
                }
            }
            "--help" | "-h" => {
                println!("{}", usage());
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("cyime-speech-worker: unknown argument `{other}`\n{}", usage());
                return ExitCode::from(2);
            }
        }
        index += 1;
    }

    let backend = match AnyBackend::new(&backend_name) {
        Ok(backend) => backend,
        Err(message) => {
            eprintln!("cyime-speech-worker: {message}");
            return ExitCode::from(2);
        }
    };

    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = BufReader::new(stdin.lock());
    let writer = BufWriter::new(stdout.lock());
    match run_worker(reader, writer, backend) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("cyime-speech-worker: worker loop failed: {err}");
            ExitCode::FAILURE
        }
    }
}
