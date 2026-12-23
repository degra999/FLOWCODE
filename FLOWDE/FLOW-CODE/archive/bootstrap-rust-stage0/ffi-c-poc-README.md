# C ABI proof of concept

This standalone proof of concept tests one deliberately small interoperability case: call the system C math library's `sqrt` function through a C wrapper from a Rust host. It does not add FFI syntax or native-code generation to FlowCode.

Run from the project root on Linux with a C compiler and Rust installed:

```sh
./examples/ffi-c/run.sh
```

The wrapper ABI in `../../examples/ffi-c/flow_math.h` is:

```c
int32_t flow_sqrt_f64(double input, double *output);
```

Contract:

- `double` and `int32_t` use the C ABI scalar types; no FlowCode or Rust internal value/layout crosses the boundary.
- The caller owns `output`; it must point to aligned, writable storage for one `double` during the call. The callee never retains the pointer or allocates memory for the caller.
- Status `0` means success and initializes `*output`. Status `1` means a negative or NaN input and leaves output untouched. Status `2` means a null output pointer and leaves memory untouched. Other status values are reserved.
- The Rust wrapper only reads `MaybeUninit<f64>` after a success status and converts known failures into a typed Rust `Result`.

The test runner compiles a shared C library, links it into a Rust test host, checks normal/domain/null-pointer behavior, and runs an example returning `9` for `sqrt(81)`. This establishes only a narrow C ABI and ownership/error-handling pattern. It is not a FlowCode FFI implementation, a portable ABI guarantee for FlowCode, or evidence of zero-cost calls.
