use std::ffi::c_void;
use std::sync::Arc;
use std::sync::Mutex;

#[derive(Debug, PartialEq)]
enum Event {
  Created(usize),
  Posted(usize),
}

struct Recorder(Arc<Mutex<Vec<Event>>>);

impl Recorder {
  fn posted(&self, isolate_ptr: *mut c_void) {
    self
      .0
      .lock()
      .unwrap()
      .push(Event::Posted(isolate_ptr as usize));
  }
}

// Every kind of post is recorded and the task dropped unrun: the default of a
// post method runs the task at once, which V8 forbids while it collects
// garbage (it posts a FinalizationRegistry cleanup there, non-nestable).
impl v8::PlatformImpl for Recorder {
  fn post_task(&self, isolate_ptr: *mut c_void, _task: v8::Task) {
    self.posted(isolate_ptr);
  }

  fn post_non_nestable_task(&self, isolate_ptr: *mut c_void, _task: v8::Task) {
    self.posted(isolate_ptr);
  }

  fn post_delayed_task(
    &self,
    isolate_ptr: *mut c_void,
    _task: v8::Task,
    _delay_in_seconds: f64,
  ) {
    self.posted(isolate_ptr);
  }

  fn post_non_nestable_delayed_task(
    &self,
    isolate_ptr: *mut c_void,
    _task: v8::Task,
    _delay_in_seconds: f64,
  ) {
    self.posted(isolate_ptr);
  }

  fn post_idle_task(&self, isolate_ptr: *mut c_void, _task: v8::IdleTask) {
    self.posted(isolate_ptr);
  }

  fn isolate_created(&self, isolate_ptr: *mut c_void) {
    self
      .0
      .lock()
      .unwrap()
      .push(Event::Created(isolate_ptr as usize));
  }
}

fn isolate_address(isolate: &v8::Isolate) -> usize {
  // `UnsafeRawIsolatePtr` is `repr(transparent)` over the pointer.
  unsafe { std::mem::transmute(isolate.as_raw_isolate_ptr()) }
}

/// A task runner is made for each isolate as it is set up, before the isolate
/// posts a task, and again for one made at the address a disposed one had.
#[test]
fn a_new_isolate_is_announced_before_its_first_task() {
  let events = Arc::new(Mutex::new(Vec::new()));

  v8::V8::initialize_platform(
    v8::new_custom_platform(0, false, true, Recorder(events.clone()))
      .make_shared(),
  );
  v8::V8::initialize();

  let mut reused = false;

  for _ in 0..200 {
    let first = v8::Isolate::new(Default::default());
    let address = isolate_address(&first);
    drop(first);

    events.lock().unwrap().clear();

    let mut second = v8::Isolate::new(Default::default());
    if isolate_address(&second) != address {
      continue;
    }
    reused = true;

    assert!(
      events.lock().unwrap().contains(&Event::Created(address)),
      "the isolate made at a reused address was not announced"
    );

    // A cleanup task for a collected FinalizationRegistry entry is posted to
    // the platform, so the isolate posts after it was announced. The context
    // stays alive (the registry must outlive the collected object) in a global.
    let _context = {
      v8::scope!(let scope, &mut second);
      let context = v8::Context::new(scope, Default::default());
      let scope = &mut v8::ContextScope::new(scope, context);
      let source = v8::String::new(
        scope,
        "globalThis.registry = new FinalizationRegistry(() => {});
         (() => { registry.register({}, 1); })();",
      )
      .unwrap();
      v8::Script::compile(scope, source, None)
        .unwrap()
        .run(scope)
        .unwrap();
      v8::Global::new(scope, context)
    };
    // Collection can take a few passes, and the cleanup task is posted after.
    for _ in 0..100 {
      second.low_memory_notification();
      if events.lock().unwrap().contains(&Event::Posted(address)) {
        break;
      }
      std::thread::sleep(std::time::Duration::from_millis(20));
    }

    let events = events.lock().unwrap();
    let created = events.iter().position(|e| *e == Event::Created(address));
    let posted = events.iter().position(|e| *e == Event::Posted(address));

    assert!(posted.is_some(), "no task was posted: {events:?}");
    assert!(created < posted, "a task came before the announcement");
    break;
  }
  assert!(reused, "the allocator never reused an isolate address");

  unsafe { v8::V8::dispose() };
  v8::V8::dispose_platform();
}
