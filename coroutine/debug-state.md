# 🐞 Debugger state across coroutines

### ⚠️ TL;DR

`Debug::ThreadLocal` is archived and restored with the V8 thread, and a coroutine switch is a V8 thread switch.
Two of its fields describe the isolate, not the thread that ran when they changed, so the patch moves them to `Debug` members that no switch archives.
Without that, a `Debugger.pause` armed in a coroutine that ends is lost, and two coroutines hand out the same breakpoint id.

| Field                           | Before                       | Now                     | Symptom it fixes                                                                           |
| ------------------------------- | ---------------------------- | ----------------------- | ------------------------------------------------------------------------------------------ |
| `break_on_next_function_call_`  | `ThreadLocal`, archived      | `Debug` member          | A pause requested of an idle program lands on the next function call of any coroutine     |
| `last_breakpoint_id_`           | `ThreadLocal`, archived      | `Debug` member          | Breakpoint ids are unique per isolate, so `removeBreakpoint` never removes another's break |

## 🔎 Classification of `ThreadLocal`

Classified by readers, as in [UPGRADE.md](UPGRADE.md).
A field stays per thread when it describes a stack, a frame or a step in progress of that thread's JS.

| Field                                                                          | Verdict    | Why                                                                                                    |
| ------------------------------------------------------------------------------ | ---------- | ------------------------------------------------------------------------------------------------------ |
| `current_debug_scope_`, `break_frame_id_`                                      | per thread | Name frames and scopes of one stack                                                                    |
| `last_step_action_`, `last_statement_position_`, `last_bytecode_offset_`       | per thread | A step runs on one stack; `RestoreDebug` re-arms the one-shot breakpoints for the restored thread      |
| `last_frame_count_`, `target_frame_count_`, `fast_forward_to_return_`          | per thread | Counted against one stack                                                                              |
| `ignore_step_into_function_`, `return_value_`, `suspended_generator_`          | per thread | Heap values of one pause; visited as roots through `Iterate`                                           |
| `restart_frame_id_`, `restart_inline_frame_index_`                             | per thread | Frame ids of one stack                                                                                 |
| `muted_function_`, `muted_position_`                                           | per thread | The location muted after a break of this stack                                                         |
| `scheduled_break_on_next_function_call_`                                       | per thread | Set by the stack check of the break being served and cleared before it returns to the same stack       |
| `break_on_next_function_call_`                                                 | isolate    | A request of the inspector, made when no JS runs; any coroutine may be the next to call a function    |
| `last_breakpoint_id_`                                                          | isolate    | A counter that ids breakpoints of the isolate; a per-thread copy repeats ids across coroutines        |

## 🧩 What the patch changes

| Place                  | Change                                                                                                                                              |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `debug.h`              | Both fields are `Debug` members with default initialisers; `InitThread` is stock `ThreadInit` again                                                |
| `Debug::ThreadInit`    | No longer resets them, so a new coroutine does not clear the pause or restart the ids                                                               |
| `Debug::ArchiveDebug`  | Plain copy of `thread_local_`; the earlier carry of the pause flag to the next thread is gone, because the flag is no longer in the copy            |
| `Debug::RestoreDebug`  | Ends with `UpdateHookOnFunctionCall()`                                                                                                              |
| `ClearStepping`, `SetBreakOnNextFunctionCall`, `ClearBreakOnNextFunctionCall`, `UpdateHookOnFunctionCall`, the two breakpoint id sites | Read and write the member                                  |

`hook_on_function_call_` is one flag of the isolate computed from the current thread's step action and the pause flag.
Restoring another thread's `last_step_action_` changes that input, so `RestoreDebug` recomputes it, or a pause requested in one coroutine would be hooked only while that coroutine's own state is current.

## ⚖️ Behaviour to know

`ClearStepping` on one coroutine now clears a pause request another inspector session made.
That is what single-thread V8 does: there `thread_local_` is the one copy, and `ClearStepping` sets `break_on_next_function_call_` to false unconditionally, so the same two calls on one thread clear it too.
The patch makes the coroutines see the one request a single thread would.

## 🧪 Tests

`v8-coroutine/tests/debug_state.rs` in [ngot/v8_coroutine_rust](https://github.com/ngot/v8_coroutine_rust) holds them.
They are not in `per_variable.rs`, whose rule covers C++ `thread_local`s through `CoroutineLocal` slots; these fields are not `thread_local`s, only members of a struct V8 archives per thread.

| Test                                         | Checks                                                                       |
| -------------------------------------------- | ---------------------------------------------------------------------------- |
| `a_pause_request_is_isolate_wide`            | A pause armed while one coroutine runs stops the next call of another        |
| `a_pause_request_stops_once`                 | One request pauses once, not once per coroutine                              |
| `breakpoint_ids_are_isolate_wide_*`          | Ids differ across coroutines, and removing either one leaves the other armed |

`V8_COROUTINE_PATCH_VERSION` is 24; the patch has no new `thread_local`, so `thread_locals.txt` is unchanged.
