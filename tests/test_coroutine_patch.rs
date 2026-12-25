// The archive this branch builds carries coroutine/coroutine-local.patch: every C
// export the patch adds links, and the patch version the archive reports is
// the one coroutine/coroutine-local.patch defines. Linking this binary at all
// proves the exports are present.

use std::ffi::c_char;
use std::ffi::c_int;
use std::ffi::c_void;

unsafe extern "C" {
  fn v8_coroutine_patch_version() -> c_int;
  fn v8_coroutine_slot_count() -> usize;
  fn v8_coroutine_slots_init(
    slots: *mut usize,
    stack_start: *mut c_void,
    stack_limit: *mut c_void,
  );
  fn v8_coroutine_slots_use(slots: *mut usize);
  fn v8_coroutine_microtask_count(isolate: *mut c_void) -> usize;
  fn v8_coroutine_microtask_peek(isolate: *mut c_void) -> isize;
  fn v8_coroutine_microtask_take(
    isolate: *mut c_void,
    to: *mut c_void,
    owner: *mut isize,
  ) -> c_int;
  fn v8_coroutine_microtask_owner(isolate: *mut c_void, owner: isize);
  fn v8_coroutine_microtask_owner_slot(isolate: *mut c_void, slot: *mut c_void);
  fn v8_coroutine_microtask_data(
    isolate: *mut c_void,
    queue: *mut c_void,
  ) -> *mut c_void;
  fn v8_coroutine_microtask_batch(
    isolate: *mut c_void,
    queue: *mut c_void,
    turn: u32,
    max: isize,
    promise: *const c_void,
  );
  fn v8_coroutine_microtask_stop(isolate: *mut c_void);
  fn v8_coroutine_queue_microtask_function(
    isolate: *mut c_void,
  ) -> *mut c_void;
  fn v8_trace_start(categories: *const *const c_char, count: usize) -> c_int;
  fn v8_trace_stop();
  fn v8_trace_take(data: *mut *const c_char) -> usize;
  fn v8_trace_now_us() -> i64;
  fn v8_object_shape_new(
    isolate: *mut c_void,
    prototype_or_null: *const c_void,
    names: *const *const c_void,
    count: usize,
  ) -> *mut c_void;
  fn v8_object_shape_release(shape: *mut c_void);
  fn v8_object_shape_field_count(shape: *const c_void) -> usize;
  fn v8_object_shape_new_object(
    isolate: *mut c_void,
    shape: *const c_void,
    values: *const *const c_void,
    count: usize,
  ) -> *const c_void;
  fn v8_object_shape_new_objects(
    isolate: *mut c_void,
    shape: *const c_void,
    fields: *const u32,
    columns: usize,
    kinds: *const u8,
    numbers: *const f64,
    values: *const *const c_void,
    value_count: usize,
    rows: usize,
  ) -> *const c_void;
}

/// `V8_COROUTINE_PATCH_VERSION` as coroutine/coroutine-local.patch defines it.
fn patch_version_in_source() -> c_int {
  let patch = include_str!("../coroutine/coroutine-local.patch");
  patch
    .lines()
    .find_map(|line| line.strip_prefix("+#define V8_COROUTINE_PATCH_VERSION "))
    .expect("the patch defines V8_COROUTINE_PATCH_VERSION")
    .trim()
    .parse()
    .expect("V8_COROUTINE_PATCH_VERSION is a number")
}

#[test]
fn archive_carries_this_patch() {
  assert_eq!(
    unsafe { v8_coroutine_patch_version() },
    patch_version_in_source()
  );
  assert!(unsafe { v8_coroutine_slot_count() } > 0);
}

#[test]
fn clearing_the_current_slots_is_allowed() {
  unsafe { v8_coroutine_slots_use(std::ptr::null_mut()) };
}

#[test]
fn every_export_links() {
  let exports: [*const (); 22] = [
    v8_coroutine_patch_version as *const (),
    v8_coroutine_slot_count as *const (),
    v8_coroutine_slots_init as *const (),
    v8_coroutine_slots_use as *const (),
    v8_coroutine_microtask_count as *const (),
    v8_coroutine_microtask_peek as *const (),
    v8_coroutine_microtask_take as *const (),
    v8_coroutine_microtask_owner as *const (),
    v8_coroutine_microtask_owner_slot as *const (),
    v8_coroutine_microtask_data as *const (),
    v8_coroutine_microtask_batch as *const (),
    v8_coroutine_microtask_stop as *const (),
    v8_coroutine_queue_microtask_function as *const (),
    v8_trace_start as *const (),
    v8_trace_stop as *const (),
    v8_trace_take as *const (),
    v8_trace_now_us as *const (),
    v8_object_shape_new as *const (),
    v8_object_shape_release as *const (),
    v8_object_shape_field_count as *const (),
    v8_object_shape_new_object as *const (),
    v8_object_shape_new_objects as *const (),
  ];
  assert!(exports.iter().all(|export| !export.is_null()));
}

#[test]
fn typed_arrays_up_to_64_bytes_live_on_the_heap() {
  assert_eq!(v8::TYPED_ARRAY_MAX_SIZE_IN_HEAP, 64);
}

/// V8 initializes once per process; the tests that run JavaScript share it.
fn init() {
  static INIT: std::sync::Once = std::sync::Once::new();
  INIT.call_once(|| {
    v8::V8::initialize_platform(
      v8::new_default_platform(0, false).make_shared(),
    );
    v8::V8::initialize();
  });
}

thread_local! {
  /// The module whose body is running in the test below.
  static EVALUATING: std::cell::RefCell<Option<v8::Global<v8::Module>>> =
    const { std::cell::RefCell::new(None) };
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

/// Resolves `d` to the evaluating module and fails every other specifier.
fn resolve<'s>(
  context: v8::Local<'s, v8::Context>,
  specifier: v8::Local<'s, v8::String>,
  _: v8::Local<'s, v8::FixedArray>,
  _: v8::Local<'s, v8::Module>,
) -> Option<v8::Local<'s, v8::Module>> {
  v8::callback_scope!(unsafe scope, context);
  if specifier.to_rust_string_lossy(scope) == "d" {
    return EVALUATING
      .with(|d| d.borrow().as_ref().map(|d| v8::Local::new(scope, d)));
  }
  let message = v8::String::new(scope, "no such module").unwrap();
  scope.throw_exception(message.into());
  None
}

/// Links modules that import the one whose body is calling.
fn link_importers(
  scope: &mut v8::PinScope,
  _: v8::FunctionCallbackArguments,
  mut rv: v8::ReturnValue,
) {
  for source in [
    "import {d} from 'd'; globalThis.seen = d;",
    "import * as ns from 'd'; globalThis.seen = ns.d;",
    "export {d} from 'd'; export * from 'd';",
  ] {
    let module = compile(scope, source);
    assert_eq!(module.instantiate_module(scope, resolve), Some(true));
    assert!(module.evaluate(scope).is_some());
    assert_eq!(module.get_status(), v8::ModuleStatus::Evaluated);
  }
  // A failed link unwinds the graph, the evaluating module included.
  v8::tc_scope!(let tc, scope);
  let module = compile(tc, "import 'd'; import 'missing';");
  assert_eq!(module.instantiate_module(tc, resolve), None);
  assert!(tc.has_caught());
  assert_eq!(module.get_status(), v8::ModuleStatus::Uninstantiated);
  rv.set_bool(true);
}

/// A coroutine can be suspended inside a module's body while another one
/// links a module that imports it.
/// The same state on one stack: the body links the importers itself.
#[test]
fn modules_link_against_a_dependency_that_is_evaluating() {
  init();
  let isolate = &mut v8::Isolate::new(Default::default());
  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);
  let name = v8::String::new(scope, "link").unwrap();
  let link = v8::Function::new(scope, link_importers).unwrap();
  context.global(scope).set(scope, name.into(), link.into());

  let d = compile(
    scope,
    "export const d = 1; globalThis.linked = link(); export const e = 2;",
  );
  EVALUATING.with(|slot| *slot.borrow_mut() = Some(v8::Global::new(scope, d)));
  assert_eq!(d.instantiate_module(scope, resolve), Some(true));
  assert!(d.evaluate(scope).is_some());
  assert_eq!(d.get_status(), v8::ModuleStatus::Evaluated);
  let source = v8::String::new(scope, "linked && seen === 1").unwrap();
  let seen = v8::Script::compile(scope, source, None)
    .and_then(|script| script.run(scope))
    .unwrap();
  assert!(seen.is_true());
  EVALUATING.with(|slot| slot.borrow_mut().take());
}

/// The job an async generator's `yield` queues carries the owner of the code
/// that resumed the generator, as the job of an `await` does.
#[test]
fn a_yield_keeps_the_owner() {
  init();
  let isolate = &mut v8::Isolate::new(Default::default());
  isolate.set_microtasks_policy(v8::MicrotasksPolicy::Explicit);
  // SAFETY: `UnsafeRawIsolatePtr` is `repr(transparent)` over the pointer.
  let raw: *mut c_void =
    unsafe { std::mem::transmute(isolate.as_raw_isolate_ptr()) };
  v8::scope!(let scope, isolate);
  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);
  let source = "(async function* () { yield 1; })().next()";
  let source = v8::String::new(scope, source).unwrap();
  let script = v8::Script::compile(scope, source, None).unwrap();
  unsafe { v8_coroutine_microtask_owner(raw, 7) };
  script.run(scope).unwrap();
  unsafe { v8_coroutine_microtask_owner(raw, 0) };
  assert_eq!(unsafe { v8_coroutine_microtask_peek(raw) }, 7);
}
