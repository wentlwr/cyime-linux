use cyime_core::Engine;
use cyime_protocol::*;
use std::time::Instant;

fn key(engine: &mut Engine, c: char) -> EngineReply {
    engine.command(UiCommand::Key(KeyEvent::press(KeyCode::Char(c))))
}

fn main() {
    let mut config = Config::default();
    config.schema = "double_pinyin_flypy".to_string();

    let t = Instant::now();
    let mut engine = Engine::with_dicts(config.clone());
    println!("engine_with_dicts: {:.3} ms", t.elapsed().as_secs_f64() * 1e3);

    for c in "nihkui".chars() {
        let t = Instant::now();
        let reply = key(&mut engine, c);
        println!(
            "first-session key {c}: {:.3} ms  code={} cands={} composing={}",
            t.elapsed().as_secs_f64() * 1e3,
            reply.snapshot.input_code,
            reply.snapshot.candidates.len(),
            reply.snapshot.composing
        );
    }

    let t = Instant::now();
    let mut second = Engine::with_dicts(config);
    println!("engine_with_dicts #2: {:.3} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    let reply = key(&mut second, 'n');
    println!(
        "second-session first key n: {:.3} ms code={} cands={}",
        t.elapsed().as_secs_f64() * 1e3,
        reply.snapshot.input_code,
        reply.snapshot.candidates.len()
    );
    for c in "ih".chars() {
        let t = Instant::now();
        let reply = key(&mut second, c);
        println!(
            "second-session key {c}: {:.3} ms code={} cands={}",
            t.elapsed().as_secs_f64() * 1e3,
            reply.snapshot.input_code,
            reply.snapshot.candidates.len()
        );
    }
}
