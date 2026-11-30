// Every isolate allocates cppgc pages while it starts. Without Oilpan's cage
// each page is its own aligned reservation, which Windows hands out with a
// reserve, release and reserve-again step that threads can race for; losing
// the race reported an out of memory. Create isolates from many more threads
// than the neighbouring test does, so that the race is covered on its own.
#![cfg(not(target_arch = "aarch64"))]

use std::thread;

#[test]
fn concurrent_cppgc_page_reservation() {
  let platform = v8::new_default_platform(0, false).make_shared();
  v8::V8::initialize_platform(platform);
  v8::V8::initialize();

  for round in 0..250 {
    eprintln!("round {round}");

    let threads = (0..64)
      .map(|_| {
        thread::spawn(|| {
          for _ in 0..2 {
            v8::Isolate::new(Default::default());
          }
        })
      })
      .collect::<Vec<_>>();

    for join_handle in threads {
      join_handle.join().unwrap();
    }
  }

  unsafe { v8::V8::dispose() };
  v8::V8::dispose_platform();
}
