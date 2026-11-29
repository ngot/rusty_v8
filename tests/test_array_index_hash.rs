// A table of numeric-string keys must not be driven quadratic by choosing the
// keys: with `v8_enable_seeded_array_index_hash` the hash of a decimal string
// that could be an array index is mixed with the isolate's hash seed, so keys
// that collide in an unseeded hash (a chain of consecutive probe slots) do not.
//
// The workload is Node's regression test for https://hackerone.com/reports/3511792:
// 2^17 strings that walk the probe sequence of one bucket, then 2^17 repeats
// of one string, as JSON text parsed into an object.

use std::time::Duration;
use std::time::Instant;

const WORKLOAD: &str = r#"
(function (kind) {
  const payload = [];
  const val = 1234;
  const MOD = 2 ** 19;
  const CHN = 2 ** 17;
  const REP = 2 ** 17;
  if (kind === 'benign') {
    for (let i = 0; i < CHN + REP; i++) payload.push(`${val + i}`);
  } else {
    let j = val + MOD;
    for (let i = 1; i < CHN; i++) {
      payload.push(`${j}`);
      j = (j + i) % MOD;
    }
    for (let k = 0; k < REP; k++) payload.push(`${val}`);
  }
  JSON.parse(JSON.stringify({ data: payload }));
})
"#;

// Runs the workload; `None` when it was still running at `limit`.
fn run(kind: &str, limit: Option<Duration>) -> Option<Duration> {
  let isolate = &mut v8::Isolate::new(Default::default());
  let handle = isolate.thread_safe_handle();
  let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));

  if let Some(limit) = limit {
    let done = done.clone();
    std::thread::spawn(move || {
      let end = Instant::now() + limit;
      while Instant::now() < end {
        if done.load(std::sync::atomic::Ordering::SeqCst) {
          return;
        }
        std::thread::sleep(Duration::from_millis(20));
      }
      handle.terminate_execution();
    });
  }

  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);
  let source = v8::String::new(scope, WORKLOAD).unwrap();
  let function = v8::Script::compile(scope, source, None)
    .unwrap()
    .run(scope)
    .unwrap();
  let function = v8::Local::<v8::Function>::try_from(function).unwrap();
  let argument = v8::String::new(scope, kind).unwrap().into();
  let receiver = v8::undefined(scope).into();

  let start = Instant::now();
  let result = function.call(scope, receiver, &[argument]);
  let elapsed = start.elapsed();
  done.store(true, std::sync::atomic::Ordering::SeqCst);

  result.map(|_| elapsed)
}

#[test]
fn colliding_numeric_keys_do_not_flood_the_table() {
  v8::V8::initialize_platform(
    v8::new_unprotected_default_platform(0, false).make_shared(),
  );
  v8::V8::initialize();

  let benign = run("benign", None).expect("the benign workload finishes");
  // Node's bound: ten times the benign run, with a floor for a very fast one.
  let limit = (benign * 10).max(Duration::from_secs(5));
  let malicious = run("malicious", Some(limit));

  assert!(
    malicious.is_some(),
    "hash flooding: the benign workload took {benign:?}, the colliding one \
     was still running after {limit:?}"
  );
}
