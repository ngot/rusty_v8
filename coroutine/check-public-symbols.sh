#!/usr/bin/env bash
# V8's build hides every symbol with -fvisibility=hidden, and a native module
# compiled against V8's headers resolves the public API from the executable
# that loads it. The archive therefore has to export the public API with
# default visibility; `v8_expose_public_symbols=true` in build.rs makes that
# happen. This fails when the switch is dropped or stops working.
set -euo pipefail
archive=$1
if [ ! -f "$archive" ]; then
  echo "no archive at $archive" >&2
  exit 1
fi
# $5 is Bind, $6 Vis, $7 Ndx, $8 Name; undefined references in the archive's
# members are GLOBAL DEFAULT too, so only definitions count.
symbols=$(readelf -sW "$archive" | awk '$5 == "GLOBAL" && $6 == "DEFAULT" && $7 != "UND" { print $8 }')
v8=$(printf '%s\n' "$symbols" | grep -c '_ZN2v8' || true)
cppgc=$(printf '%s\n' "$symbols" | grep -c '_ZN5cppgc' || true)
echo "default-visibility symbols: $v8 V8, $cppgc cppgc"
# V8 15.2's public API is about 1,900 symbols and cppgc about 110; the bounds
# leave room for a V8 update without letting a hidden build through.
if [ "$v8" -lt 1000 ] || [ "$cppgc" -lt 20 ]; then
  echo "the archive does not export V8's public API; is v8_expose_public_symbols set?" >&2
  exit 1
fi

# A Node C++ addon that allocates cppgc objects references these from the
# executable that loads it. They exist only while V8 uses the runtime GCInfo
# table; `cppgc_enable_object_section_gcinfo=false` in build.rs keeps them.
# Their signatures name `std::atomic` and `std::shared_ptr`, whose mangled
# form is `std` under the system libstdc++ (Linux x64) but `std::__Cr` under
# Chromium's libc++ (the other targets), so match the name prefix.
required=(
  _ZN5cppgc8internal22EnsureGCInfoIndexTrait17EnsureGCInfoIndexE
  _ZN5cppgc8internal33MakeGarbageCollectedTraitInternal8AllocateERNS_16AllocationHandleEm
  _ZN2v87CppHeap19GetAllocationHandleEv
  _ZNK2v87Isolate10GetCppHeapEv
)
for symbol in "${required[@]}"; do
  if ! printf '%s\n' "$symbols" | grep -q "$symbol"; then
    echo "the archive exports no $symbol; is cppgc_enable_object_section_gcinfo false?" >&2
    exit 1
  fi
done
