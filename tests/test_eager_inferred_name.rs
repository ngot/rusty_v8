// A function that V8 compiles eagerly (as a code cache of a whole script does)
// keeps the name the parser inferred for it: `o.f = function () {}` is `o.f` in
// a stack trace. Eagerly compiled functions never have the uncompiled data that
// carries the inferred name, so without the patch it was the empty string.

use v8::script_compiler::{CompileOptions, NoCacheReason, Source};

const SOURCE: &str = r#"
Error.prepareStackTrace = (error, frames) => String(frames[0].getFunctionName());
var o = {};
o.f = function () { return new Error().stack; };
o.f();
"#;

fn name(options: CompileOptions) -> String {
  let isolate = &mut v8::Isolate::new(Default::default());
  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);
  let code = v8::String::new(scope, SOURCE).unwrap();
  let mut source = Source::new(code, None);
  let script = v8::script_compiler::compile(
    scope,
    &mut source,
    options,
    NoCacheReason::NoReason,
  )
  .unwrap();
  let result = script.run(scope).unwrap();
  result.to_rust_string_lossy(scope)
}

#[test]
fn an_eagerly_compiled_function_keeps_its_inferred_name() {
  v8::V8::initialize_platform(
    v8::new_unprotected_default_platform(0, false).make_shared(),
  );
  v8::V8::initialize();
  assert_eq!(name(CompileOptions::NoCompileOptions), "o.f");
  assert_eq!(name(CompileOptions::EagerCompile), "o.f");
}
