// Young GCs skip the startup and shared heap object caches, whose entries are
// never young. What a context deserialized from a snapshot reaches through
// them must stay usable across young and full GCs.

const SETUP: &str = r#"
  globalThis.table = { "a snapshot key": ["a snapshot string", 1.5, 12n] };
  globalThis.greet = (name) => `hello ${name}`;
  greet("snapshot");
"#;

// A block, as every round runs it again in the same context.
const CHECK: &str = r#"{
  const key = ["a", "snapshot", "key"].join(" ");
  for (let i = 0; i < 1e4; i++) ({ i, s: `young ${i}` });
  greet(table[key].join()) === "hello a snapshot string,1.5,12";
}"#;

fn run<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  source: &str,
) -> v8::Local<'s, v8::Value> {
  let source = v8::String::new(scope, source).unwrap();
  v8::Script::compile(scope, source, None)
    .unwrap()
    .run(scope)
    .unwrap()
}

#[test]
fn young_gcs_keep_what_a_snapshot_context_reaches() {
  v8::V8::set_flags_from_string("--expose-gc");
  v8::V8::initialize_platform(v8::new_default_platform(0, false).make_shared());
  v8::V8::initialize();

  let blob = {
    let mut creator = v8::Isolate::snapshot_creator(None, None);
    {
      v8::scope!(let scope, &mut creator);
      let context = v8::Context::new(scope, Default::default());
      let scope = &mut v8::ContextScope::new(scope, context);
      run(scope, SETUP);
      scope.set_default_context(context);
    }
    creator.create_blob(v8::FunctionCodeHandling::Keep).unwrap()
  };

  let params = v8::CreateParams::default().snapshot_blob(blob);
  let isolate = &mut v8::Isolate::new(params);
  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);

  for round in 0..20 {
    let kind = if round % 5 == 4 {
      v8::GarbageCollectionType::Full
    } else {
      v8::GarbageCollectionType::Minor
    };
    scope.request_garbage_collection_for_testing(kind);
    assert!(run(scope, CHECK).is_true(), "round {round}");
  }
}
