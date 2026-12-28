// `Module::set_source_text_module_export`, which the coroutine patch adds:
// every reader of a binding sees the written value, optimised code included.

/// The dependency: it reads its own `const`, so its code is checked too.
const DEPENDENCY: &str = "
  export const value = 1;
  export default 'default';
  export function name() { return 'name'; }
  export function own() { return value; }
  for (const f of [own]) {
    %PrepareFunctionForOptimization(f);
    f(); f();
    %OptimizeFunctionOnNextCall(f);
    f();
  }
";

/// Re-exports by name and by star.
const BARREL: &str = "export * from 'd'; export {value as alias} from 'd';";

/// Imports the bindings and optimises readers of them.
const IMPORTER: &str = "
  import {value, default as fallback, name, own} from 'd';
  import {alias} from 'barrel';
  import * as ns from 'barrel';
  function imported() { return value; }
  function all() {
    return [value, alias, ns.value, own(), fallback, name()].join();
  }
  for (const [f, tier] of [
    [imported, '%OptimizeMaglevOnNextCall'],
    [all, '%OptimizeFunctionOnNextCall'],
  ]) {
    %PrepareFunctionForOptimization(f);
    f(); f();
    eval(`${tier}(f)`);
    f();
  }
  globalThis.tiers = () =>
    [%ActiveTierIsMaglev(imported), %ActiveTierIsTurbofan(all)].join();
  globalThis.imported = imported;
  globalThis.all = all;
";

thread_local! {
  static MODULES: std::cell::RefCell<Vec<(&'static str, v8::Global<v8::Module>)>>
    = const { std::cell::RefCell::new(Vec::new()) };
}

fn compile<'s>(
  scope: &mut v8::PinScope<'s, '_>,
  source: &str,
) -> v8::Local<'s, v8::Module> {
  let source = v8::String::new(scope, source).unwrap();
  let name = v8::String::new(scope, "test.mjs").unwrap();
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
    true,
    None,
  );
  let mut source = v8::script_compiler::Source::new(source, Some(&origin));
  v8::script_compiler::compile_module(scope, &mut source).unwrap()
}

fn resolve<'s>(
  context: v8::Local<'s, v8::Context>,
  specifier: v8::Local<'s, v8::String>,
  _: v8::Local<'s, v8::FixedArray>,
  _: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Module>> {
  v8::callback_scope!(unsafe scope, context);
  let specifier = specifier.to_rust_string_lossy(scope);
  MODULES.with(|modules| {
    modules
      .borrow()
      .iter()
      .find(|(name, _)| *name == specifier)
      .map(|(_, module)| v8::Local::new(scope, module))
  })
}

fn run(scope: &mut v8::PinScope, source: &str) -> String {
  let source = v8::String::new(scope, source).unwrap();
  let script = v8::Script::compile(scope, source, None).unwrap();
  script.run(scope).unwrap().to_rust_string_lossy(scope)
}

#[test]
fn writes_reach_every_reader() {
  v8::V8::set_flags_from_string("--allow-natives-syntax --maglev");
  v8::V8::initialize_platform(v8::new_default_platform(0, false).make_shared());
  v8::V8::initialize();
  let isolate = &mut v8::Isolate::new(Default::default());
  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);

  let mut graph = Vec::new();
  for (name, source) in
    [("d", DEPENDENCY), ("barrel", BARREL), ("main", IMPORTER)]
  {
    let module = compile(scope, source);
    let global = v8::Global::new(scope, module);
    MODULES.with(|modules| modules.borrow_mut().push((name, global)));
    graph.push(module);
  }
  let main = graph[2];
  assert_eq!(main.instantiate_module(scope, resolve), Some(true));
  assert!(main.evaluate(scope).is_some());
  assert_eq!(main.get_status(), v8::ModuleStatus::Evaluated);
  // Both readers are optimised before the first write.
  assert_eq!(run(scope, "tiers()"), "true,true");
  assert_eq!(run(scope, "all()"), "1,1,1,1,default,name");

  let string = |scope: &mut v8::PinScope<'_, '_>, text: &str| {
    v8::Global::new(scope, v8::String::new(scope, text).unwrap())
  };
  // A named re-export writes the declaring module's binding.
  for (module, export, value, expected) in [
    (0, "value", "2", "2,2,2,2,default,name"),
    (1, "alias", "3", "3,3,3,3,default,name"),
    (1, "value", "4", "4,4,4,4,default,name"),
    (0, "default", "mocked", "4,4,4,4,mocked,name"),
  ] {
    let export = string(scope, export);
    let export = v8::Local::new(scope, export);
    let value = string(scope, value);
    let value = v8::Local::new(scope, value);
    assert_eq!(
      graph[module].set_source_text_module_export(scope, export, value.into()),
      Some(true)
    );
    assert_eq!(run(scope, "all()"), expected);
  }
  assert_eq!(run(scope, "imported()"), "4");

  let export = v8::String::new(scope, "name").unwrap();
  let replacement = v8::Script::compile(
    scope,
    v8::String::new(scope, "() => 'other'").unwrap(),
    None,
  )
  .unwrap()
  .run(scope)
  .unwrap();
  assert_eq!(
    graph[0].set_source_text_module_export(scope, export, replacement),
    Some(true)
  );
  assert_eq!(run(scope, "all()"), "4,4,4,4,mocked,other");

  v8::tc_scope!(let tc, scope);
  let export = v8::String::new(tc, "missing").unwrap();
  let value = v8::null(tc).into();
  assert_eq!(
    graph[0].set_source_text_module_export(tc, export, value),
    None
  );
  let error = tc.exception().unwrap().to_rust_string_lossy(tc);
  assert!(error.starts_with("ReferenceError"), "{error}");
  MODULES.with(|modules| modules.borrow_mut().clear());
}
