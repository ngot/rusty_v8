// A wrapped function (`ScriptCompiler::CompileFunction`, what a CommonJS
// loader compiles a module with) is found again in the script cache by its
// source and its parameter names, as a script is. The patch keeps a script's
// top-level function only from a second compile, so the third compile of the
// same text returns the function the second made.
//
// The put used to leave the parameter names out of the entry's key while the
// lookup matched on them, so no put ever found an earlier entry: every compile
// added one more entry for the same source and the lookup kept returning the
// first, whose function was never stored.

use v8::script_compiler::{CompileOptions, NoCacheReason, Source};

const SOURCE: &str = "exports.answer = 42; /* padding to make the compile real */";

fn compile<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  parameters: &[&str],
) -> v8::Local<'s, v8::Function> {
  let parameters: Vec<_> = parameters
    .iter()
    .map(|name| v8::String::new(scope, name).unwrap())
    .collect();
  let name = v8::String::new(scope, "/app/module.js").unwrap();
  let origin = v8::ScriptOrigin::new(
    scope,
    name.into(),
    0,
    0,
    false,
    0,
    None,
    false,
    false,
    false,
    None,
  );
  let code = v8::String::new(scope, SOURCE).unwrap();
  let mut source = Source::new(code, Some(&origin));
  v8::script_compiler::compile_function(
    scope,
    &mut source,
    &parameters,
    &[],
    CompileOptions::NoCompileOptions,
    NoCacheReason::NoReason,
  )
  .unwrap()
}

#[test]
fn a_wrapped_function_compiled_again_is_found_in_the_script_cache() {
  v8::V8::initialize_platform(
    v8::new_unprotected_default_platform(0, false).make_shared(),
  );
  v8::V8::initialize();
  let isolate = &mut v8::Isolate::new(Default::default());
  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);

  // All four stay reachable, so no Script dies between the compiles.
  let ids: Vec<i32> = (0..4)
    .map(|_| compile(scope, &["exports", "require"]).script_id())
    .collect();

  assert_ne!(ids[0], ids[1], "the second compile starts from a new Script");
  assert_eq!(ids[1], ids[2], "the third compile missed the cache: {ids:?}");
  assert_eq!(ids[1], ids[3], "the fourth compile missed the cache: {ids:?}");

  // Other parameter names are another function.
  let other = compile(scope, &["exports"]).script_id();
  assert_ne!(other, ids[1]);
}
