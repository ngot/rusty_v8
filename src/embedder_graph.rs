//! Embedder objects in a heap snapshot (`v8-profiler.h`).
//!
//! An embedder registers one build callback on its isolate with
//! [`Isolate::add_build_embedder_graph_callback`]. V8 invokes it during heap
//! snapshot generation, on the isolate's thread. Inside it, add the embedder
//! objects with [`EmbedderGraph::add_node`] and their references with
//! [`EmbedderGraph::add_edge`], and use [`EmbedderGraph::v8_node`] for a V8
//! value an embedder object holds.
//!
//! A node is named `prefix + " " + name` when it has a prefix (`"Node /"` and
//! `"Histogram"` become `"Node / Histogram"`), and a node added with a wrapper
//! merges with that value's node in the snapshot.

use std::ffi::{CStr, c_char, c_void};

use crate::support::Opaque;
use crate::{Array, Isolate, Local, Object, PinScope, RealIsolate, Value};

/// An opaque V8 embedder-graph node; only the graph hands these out.
#[repr(C)]
pub struct EmbedderNodeOpaque(Opaque);

/// A node in the graph, valid while the graph (the callback) is alive.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EmbedderNode(*mut EmbedderNodeOpaque);

/// The graph V8 passes to a build callback (`v8::EmbedderGraph`).
#[repr(C)]
pub struct EmbedderGraph(Opaque);

/// `HeapProfiler::BuildEmbedderGraphCallback`: called during snapshot
/// generation with the isolate, the graph, and the data registered with the
/// callback.
pub type BuildEmbedderGraphCallback = unsafe extern "C" fn(
  isolate: *mut RealIsolate,
  graph: *mut EmbedderGraph,
  data: *mut c_void,
);

unsafe extern "C" {
  fn v8__HeapProfiler__AddBuildEmbedderGraphCallback(
    isolate: *mut RealIsolate,
    callback: BuildEmbedderGraphCallback,
    data: *mut c_void,
  );

  fn v8__EmbedderGraph__AddNode(
    graph: *mut EmbedderGraph,
    name: *const c_char,
    name_size: usize,
    prefix: *const c_char,
    prefix_size: usize,
    size: usize,
    is_root: bool,
    wrapper: *const Value,
  ) -> *mut EmbedderNodeOpaque;

  fn v8__EmbedderGraph__V8Node(
    graph: *mut EmbedderGraph,
    value: *const Value,
  ) -> *mut EmbedderNodeOpaque;

  fn v8__EmbedderGraph__AddEdge(
    graph: *mut EmbedderGraph,
    from: *mut EmbedderNodeOpaque,
    to: *mut EmbedderNodeOpaque,
    name: *const c_char,
  );

  fn v8__EmbedderGraph__AddWeakEdge(
    graph: *mut EmbedderGraph,
    from: *mut EmbedderNodeOpaque,
    to: *mut EmbedderNodeOpaque,
    name: *const c_char,
  );

  fn v8__EmbedderGraph__AddNativeSize(graph: *mut EmbedderGraph, size: usize);

  fn v8__Isolate__BuildEmbedderGraphToArray(
    isolate: *mut RealIsolate,
    values: *const *const Value,
    count: usize,
  ) -> *const Array;

  fn v8__HeapProfiler__QueryObjects(
    isolate: *mut RealIsolate,
    prototype: *const Object,
  ) -> *const Array;
}

impl Isolate {
  /// Registers V8's build-embedder-graph callback for this isolate.
  ///
  /// The callback runs on the isolate's thread during heap snapshot
  /// generation. `data` is passed back to it unchanged and must stay valid
  /// (at least) until the isolate is dropped.
  ///
  /// # Safety
  ///
  /// The callback must only touch the isolate through the graph during the
  /// snapshot, and must not trigger a garbage collection. Registering a
  /// second callback is allowed; V8 calls each of them.
  pub unsafe fn add_build_embedder_graph_callback(
    &mut self,
    callback: BuildEmbedderGraphCallback,
    data: *mut c_void,
  ) {
    unsafe {
      v8__HeapProfiler__AddBuildEmbedderGraphCallback(
        self.as_real_ptr(),
        callback,
        data,
      )
    }
  }
}

/// `v8.queryObjects(prototype)`: every object of the current context whose
/// prototype chain contains `prototype`, as Node's `node:v8` exposes it.
pub fn query_objects<'s>(
  scope: &mut PinScope<'s, '_>,
  prototype: Local<'s, Object>,
) -> Option<Local<'s, Array>> {
  let isolate = unsafe { scope.as_raw_isolate_ptr() };
  unsafe {
    Local::from_raw(v8__HeapProfiler__QueryObjects(
      isolate.as_real_ptr(),
      &*prototype,
    ))
  }
}

/// Builds the embedder graph now and returns it as a JS array of nodes:
/// `{ name, isRoot, size, edges: [{ name, to }], wraps?, value? }`, the shape
/// Node's `internalBinding('heap_utils').buildEmbedderGraph` returns. Each of
/// `values` is added as a V8 node, so a test can tell the graph has one node
/// per distinct value.
///
/// `scope` must be the current scope; the array's lifetime is its.
pub fn build_embedder_graph_array<'s>(
  scope: &mut PinScope<'s, '_>,
  values: &[Local<'s, Value>],
) -> Option<Local<'s, Array>> {
  let isolate = unsafe { scope.as_raw_isolate_ptr() };
  let raw = Local::slice_into_raw(values);
  unsafe {
    Local::from_raw(v8__Isolate__BuildEmbedderGraphToArray(
      isolate.as_real_ptr(),
      raw.as_ptr(),
      raw.len(),
    ))
  }
}

impl EmbedderGraph {
  /// The graph a build callback received.
  ///
  /// # Safety
  ///
  /// `raw` must be the pointer passed to a [`BuildEmbedderGraphCallback`], and
  /// the reference must not outlive that call.
  pub unsafe fn from_raw<'a>(raw: *mut EmbedderGraph) -> &'a mut Self {
    unsafe { &mut *raw }
  }

  /// Adds an embedder node named `name`, with `prefix` (`"Node /"`, say).
  /// `size` is the node's own memory, in bytes.
  pub fn add_node(
    &mut self,
    name: &str,
    prefix: Option<&str>,
    size: usize,
    is_root: bool,
  ) -> EmbedderNode {
    self.add_node_impl(name, prefix, size, is_root, None)
  }

  /// Adds an embedder node that merges with `wrapper`'s node in the snapshot,
  /// as a native object's JavaScript wrapper does.
  pub fn add_node_with_wrapper(
    &mut self,
    name: &str,
    prefix: Option<&str>,
    size: usize,
    is_root: bool,
    wrapper: Local<Value>,
  ) -> EmbedderNode {
    self.add_node_impl(name, prefix, size, is_root, Some(&*wrapper))
  }

  fn add_node_impl(
    &mut self,
    name: &str,
    prefix: Option<&str>,
    size: usize,
    is_root: bool,
    wrapper: Option<&Value>,
  ) -> EmbedderNode {
    let (prefix, prefix_size) = prefix
      .map_or((std::ptr::null(), 0), |prefix| {
        (prefix.as_ptr().cast::<c_char>(), prefix.len())
      });
    let node = unsafe {
      v8__EmbedderGraph__AddNode(
        self as *mut Self,
        name.as_ptr().cast::<c_char>(),
        name.len(),
        prefix,
        prefix_size,
        size,
        is_root,
        wrapper.map_or(std::ptr::null(), std::ptr::from_ref),
      )
    };
    EmbedderNode(node)
  }

  /// The node of a V8 value, for an edge from or to a JavaScript object.
  pub fn v8_node(&mut self, value: Local<Value>) -> EmbedderNode {
    EmbedderNode(unsafe {
      v8__EmbedderGraph__V8Node(self as *mut Self, &*value)
    })
  }

  /// Adds a strong reference `from -> to`, named `name`.
  ///
  /// V8 reads the name after the callback returns, so it borrows the literal
  /// rather than copying it.
  pub fn add_edge(
    &mut self,
    from: EmbedderNode,
    to: EmbedderNode,
    name: Option<&'static CStr>,
  ) {
    unsafe {
      v8__EmbedderGraph__AddEdge(
        self as *mut Self,
        from.0,
        to.0,
        name.map_or(std::ptr::null(), CStr::as_ptr),
      )
    }
  }

  /// Adds a weak reference `from -> to`, named `name`.
  pub fn add_weak_edge(
    &mut self,
    from: EmbedderNode,
    to: EmbedderNode,
    name: Option<&'static CStr>,
  ) {
    unsafe {
      v8__EmbedderGraph__AddWeakEdge(
        self as *mut Self,
        from.0,
        to.0,
        name.map_or(std::ptr::null(), CStr::as_ptr),
      )
    }
  }

  /// Adds `size` bytes that belong to no node, such as overhead the graph
  /// omits.
  pub fn add_native_size(&mut self, size: usize) {
    unsafe { v8__EmbedderGraph__AddNativeSize(self as *mut Self, size) }
  }
}
