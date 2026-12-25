//! An embedder may lower an isolate's heap limit below the initial old space
//! it was configured with; V8 keeps the latter as a minimum and must not abort.

use std::ffi::c_void;

unsafe extern "C" fn keep(_: *mut c_void, current: usize, _: usize) -> usize {
  current
}

#[test]
fn a_full_gc_under_a_limit_below_the_minimum() {
  v8::V8::set_flags_from_string("--initial-old-space-size=64");
  let platform = v8::new_default_platform(0, false).make_shared();
  v8::V8::initialize_platform(platform);
  v8::V8::initialize();

  let params = v8::CreateParams::default().heap_limits(0, 8 << 20);
  let isolate = &mut v8::Isolate::new(params);

  // Removing the callback with a limit is V8's one way to lower it.
  isolate.add_near_heap_limit_callback(keep, std::ptr::null_mut());
  isolate.remove_near_heap_limit_callback(keep, 4 << 20);
  isolate.low_memory_notification();

  assert!(isolate.get_heap_statistics().heap_size_limit() < 64 << 20);
}
