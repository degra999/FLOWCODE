#ifndef FLOWCODE_FFI_H
#define FLOWCODE_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define FLOW_FFI_ABI_VERSION 1u

typedef enum FlowCStatus {
    FLOW_STATUS_OK = 0,
    FLOW_STATUS_NULL_POINTER = 1,
    FLOW_STATUS_INVALID_UTF8 = 2,
    FLOW_STATUS_DECODE_ERROR = 3,
    FLOW_STATUS_CAPABILITY_DENIED = 4,
    FLOW_STATUS_RUNTIME_ERROR = 5,
    FLOW_STATUS_CANCELLED = 6,
    FLOW_STATUS_BUDGET_EXCEEDED = 7,
    FLOW_STATUS_UNSUPPORTED_CAP = -101
} FlowCStatus;

typedef struct FlowCBuffer {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} FlowCBuffer;

typedef struct FlowEngineHandle FlowEngineHandle;

uint32_t flow_ffi_abi_version(void);

FlowCStatus flow_engine_new_from_artifact(
    const uint8_t *artifact_ptr,
    size_t artifact_len,
    const char *project_root,
    bool allow_stdout,
    bool allow_stderr,
    bool allow_clock,
    bool allow_filesystem,
    size_t step_budget,
    FlowEngineHandle **out_handle
);

FlowCStatus flow_engine_call_main(
    FlowEngineHandle *handle,
    FlowCBuffer *out_stdout,
    FlowCBuffer *out_stderr
);

const char *flow_engine_last_error(const FlowEngineHandle *handle);

void flow_buffer_free(FlowCBuffer buffer);

void flow_engine_free(FlowEngineHandle *handle);

#ifdef __cplusplus
}
#endif

#endif /* FLOWCODE_FFI_H */
