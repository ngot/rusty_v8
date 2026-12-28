//! `Isolate::abort_concurrent_optimization`: V8 compiles a hot function on
//! another thread, and the job holds what the function holds, so a collection
//! that does not wait for the job leaves it alive.

#[test]
fn collection_frees_what_a_compile_job_held() {
  v8::V8::initialize_platform(v8::new_default_platform(0, false).make_shared());
  v8::V8::initialize();
  let isolate = &mut v8::Isolate::new(Default::default());

  for trial in 0..100 {
    let held = {
      v8::scope!(let scope, isolate);
      let context = v8::Context::new(scope, Default::default());
      let scope = &mut v8::ContextScope::new(scope, context);
      // A new source each time, so that each trial compiles anew.
      let source = format!(
        "(function make{trial}() {{
           const held = {{ n: 1 }};
           const read = () => held.n;
           let sum = 0;
           for (let i = 0; i < 5000; i++) sum += read();
           return held;
         }})()"
      );
      let source = v8::String::new(scope, &source).unwrap();
      let script = v8::Script::compile(scope, source, None).unwrap();
      let held = script.run(scope).unwrap().cast::<v8::Object>();
      v8::Weak::new(scope, held)
    };

    isolate.abort_concurrent_optimization();
    isolate.low_memory_notification();
    assert!(held.is_empty(), "trial {trial}");
  }
}
