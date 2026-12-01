// Copyright 2019-2021 the Deno authors. All rights reserved. MIT license.

use std::ffi::c_void;

mod setup {
  use std::sync::Once;

  static START: Once = Once::new();

  pub(super) fn initialize() {
    START.call_once(|| {
      assert!(
        v8::icu::set_common_data_78(align_data::include_aligned!(
          align_data::Align16,
          "../third_party/icu/common/icudtl.dat"
        ))
        .is_ok()
      );
      v8::V8::set_flags_from_string("--no_freeze_flags_after_init --expose-gc");
      v8::V8::initialize_platform(
        v8::new_unprotected_default_platform(0, false).make_shared(),
      );
      v8::V8::initialize();
    });
  }
}

unsafe extern "C" fn build_graph(
  _isolate: *mut v8::RealIsolate,
  graph: *mut v8::EmbedderGraph,
  _data: *mut c_void,
) {
  let graph = unsafe { v8::EmbedderGraph::from_raw(graph) };
  let parent = graph.add_node("Histogram", Some("Node /"), 32, false);
  let child = graph.add_node("qrde_snapshot", Some("Node /"), 64, false);

  graph.add_edge(parent, child, Some(c"qrde_snapshot"));

  let root = graph.add_node("Root", None, 0, true);

  graph.add_edge(root, parent, Some(c"histograms"));
  graph.add_native_size(16);
}

#[test]
fn embedder_graph_nodes_and_edges_reach_the_snapshot() {
  setup::initialize();

  let isolate = &mut v8::Isolate::new(Default::default());
  unsafe {
    isolate
      .add_build_embedder_graph_callback(build_graph, std::ptr::null_mut());
  }
  v8::scope!(let scope, isolate);

  let context = v8::Context::new(scope, Default::default());
  let scope = &mut v8::ContextScope::new(scope, context);
  let mut bytes = Vec::<u8>::new();

  scope.take_heap_snapshot(|chunk| {
    bytes.extend_from_slice(chunk);
    true
  });

  let snapshot = std::str::from_utf8(&bytes).unwrap();

  assert!(snapshot.contains("Node / Histogram"));
  assert!(snapshot.contains("Node / qrde_snapshot"));
  assert!(snapshot.contains("qrde_snapshot"));
  assert!(snapshot.contains("histograms"));
}
