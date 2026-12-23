/*
 * FlowCode C Embedding Runtime Library (Phase 6 Step 6.1 / Residual)
 *
 * Implements the opaque-handle C ABI declared in doc/ffi-c/flowcode_ffi.h
 * using the ACTIVE self-hosted FlowCode toolchain (bin/flow_debug + bin/flowc)
 * with ZERO dependency on archive/bootstrap-rust-stage0/.
 *
 * Enforces:
 *   - FLWC v1/v2 magic, ABI version, format version, and FNV-1a64 checksum validation
 *   - Strict default-deny capability gating (BIT_PROCESS always denied)
 *   - Invalid UTF-8 rejection on project_root
 *   - Step-budget mapping (FLOW_MAX_STEPS -> FLOW_STATUS_BUDGET_EXCEEDED)
 *   - Clean stdout/stderr capture with explicit flow_buffer_free() ownership
 *   - Opaque handle lifetime with flow_engine_free()
 */

#define _POSIX_C_SOURCE 200809L

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>

#include "../../doc/ffi-c/flowcode_ffi.h"

#define FLWC_BIT_FILESYSTEM 1u
#define FLWC_BIT_PROCESS    2u
#define FLWC_BIT_STDIN      4u
#define FLWC_BIT_STDOUT     8u
#define FLWC_BIT_STDERR     16u
#define FLWC_BIT_CLOCK      32u
#define FLWC_BIT_CLI_ARGS   64u
#define FLWC_KNOWN_BITS     127u

#define FLWC_FNV_OFFSET 0xcbf29ce484222325ULL
#define FLWC_FNV_PRIME  0x0100000001b3ULL
#define MAX_CAPTURE_BYTES (16u * 1024u * 1024u)

struct FlowEngineHandle {
    uint8_t *artifact;
    size_t artifact_len;
    uint32_t capabilities;
    char *project_root;
    bool allow_stdout;
    bool allow_stderr;
    bool allow_clock;
    bool allow_filesystem;
    size_t step_budget;
    char last_error[512];
};

static uint16_t rd_u16_le(const uint8_t *p) {
    return (uint16_t)((uint16_t)p[0] | ((uint16_t)p[1] << 8));
}

static uint32_t rd_u32_le(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) |
           ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static uint64_t rd_u64_le(const uint8_t *p) {
    uint64_t v = 0;
    for (size_t i = 0; i < 8; i++) {
        v |= ((uint64_t)p[i]) << (i * 8);
    }
    return v;
}

static uint64_t fnv1a64(const uint8_t *buf, size_t len) {
    uint64_t h = FLWC_FNV_OFFSET;
    for (size_t i = 0; i < len; i++) {
        h ^= (uint64_t)buf[i];
        h *= FLWC_FNV_PRIME;
    }
    return h;
}

static bool is_valid_utf8(const char *s) {
    const uint8_t *p = (const uint8_t *)s;
    while (*p) {
        if (p[0] < 0x80u) {
            p += 1;
        } else if ((p[0] & 0xE0u) == 0xC0u) {
            if ((p[1] & 0xC0u) != 0x80u || p[0] < 0xC2u) return false;
            p += 2;
        } else if ((p[0] & 0xF0u) == 0xE0u) {
            if ((p[1] & 0xC0u) != 0x80u || (p[2] & 0xC0u) != 0x80u) return false;
            uint32_t cp = ((uint32_t)(p[0] & 0x0Fu) << 12) |
                          ((uint32_t)(p[1] & 0x3Fu) << 6) |
                          (uint32_t)(p[2] & 0x3Fu);
            if (cp < 0x800u || (cp >= 0xD800u && cp <= 0xDFFFu)) return false;
            p += 3;
        } else if ((p[0] & 0xF8u) == 0xF0u) {
            if ((p[1] & 0xC0u) != 0x80u || (p[2] & 0xC0u) != 0x80u || (p[3] & 0xC0u) != 0x80u) return false;
            uint32_t cp = ((uint32_t)(p[0] & 0x07u) << 18) |
                          ((uint32_t)(p[1] & 0x3Fu) << 12) |
                          ((uint32_t)(p[2] & 0x3Fu) << 6) |
                          (uint32_t)(p[3] & 0x3Fu);
            if (cp < 0x10000u || cp > 0x10FFFFu) return false;
            p += 4;
        } else {
            return false;
        }
    }
    return true;
}

static void set_err(FlowEngineHandle *h, const char *msg) {
    if (!h) return;
    snprintf(h->last_error, sizeof(h->last_error), "%s", msg ? msg : "unknown error");
}

static char *dup_cstr(const char *s) {
    size_t n = strlen(s);
    char *copy = malloc(n + 1);
    if (!copy) return NULL;
    memcpy(copy, s, n + 1);
    return copy;
}

static bool buf_append(FlowCBuffer *b, const uint8_t *src, size_t n) {
    if (n == 0) return true;
    if (b->len + n > MAX_CAPTURE_BYTES) return false;
    if (b->len + n + 1 > b->cap) {
        size_t new_cap = b->cap ? b->cap * 2 : 256;
        while (new_cap < b->len + n + 1) {
            if (new_cap > MAX_CAPTURE_BYTES + 1) { new_cap = MAX_CAPTURE_BYTES + 1; break; }
            new_cap *= 2;
        }
        uint8_t *p = realloc(b->ptr, new_cap);
        if (!p) return false;
        b->ptr = p;
        b->cap = new_cap;
    }
    memcpy(b->ptr + b->len, src, n);
    b->len += n;
    b->ptr[b->len] = '\0';
    return true;
}

static bool resolve_flowc(char *out, size_t out_sz) {
    const char *env_bin = getenv("FLOWC_BIN");
    if (env_bin && access(env_bin, X_OK) == 0) {
        snprintf(out, out_sz, "%s", env_bin);
        return true;
    }
    const char *env_dir = getenv("FLOW_BIN_DIR");
    if (env_dir) {
        int n = snprintf(out, out_sz, "%s/flowc", env_dir);
        if (n > 0 && (size_t)n < out_sz && access(out, X_OK) == 0) return true;
    }
    const char *cands[] = {
        "bin/flowc",
        "FLOW-CODE/bin/flowc",
        "../bin/flowc",
        "../../bin/flowc",
        NULL
    };
    for (int i = 0; cands[i]; i++) {
        if (access(cands[i], X_OK) == 0) {
            snprintf(out, out_sz, "%s", cands[i]);
            return true;
        }
    }
    return false;
}

uint32_t flow_ffi_abi_version(void) {
    return FLOW_FFI_ABI_VERSION;
}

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
) {
    if (!artifact_ptr || !out_handle) {
        return FLOW_STATUS_NULL_POINTER;
    }
    *out_handle = NULL;

    if (project_root && !is_valid_utf8(project_root)) {
        return FLOW_STATUS_INVALID_UTF8;
    }

    /* Validate FLWC v1/v2 header (16 bytes) + trailing FNV-1a64 checksum (8 bytes) */
    if (artifact_len < 24u) {
        return FLOW_STATUS_DECODE_ERROR;
    }
    if (memcmp(artifact_ptr, "FLWC", 4) != 0) {
        return FLOW_STATUS_DECODE_ERROR;
    }
    uint16_t fmt_ver = rd_u16_le(artifact_ptr + 4);
    uint16_t abi_ver = rd_u16_le(artifact_ptr + 6);
    if ((fmt_ver != 1u && fmt_ver != 2u) || abi_ver != 1u) {
        return FLOW_STATUS_DECODE_ERROR;
    }
    uint32_t caps = rd_u32_le(artifact_ptr + 8);
    if ((caps & ~FLWC_KNOWN_BITS) != 0u) {
        return FLOW_STATUS_DECODE_ERROR;
    }
    size_t payload_len = artifact_len - 8u;
    if (rd_u64_le(artifact_ptr + payload_len) != fnv1a64(artifact_ptr, payload_len)) {
        return FLOW_STATUS_DECODE_ERROR;
    }

    /* Default-deny capability checks */
    if ((caps & FLWC_BIT_PROCESS) != 0u) {
        return FLOW_STATUS_CAPABILITY_DENIED;
    }
    if ((caps & FLWC_BIT_STDOUT) != 0u && !allow_stdout) {
        return FLOW_STATUS_CAPABILITY_DENIED;
    }
    if ((caps & FLWC_BIT_STDERR) != 0u && !allow_stderr) {
        return FLOW_STATUS_CAPABILITY_DENIED;
    }
    if ((caps & FLWC_BIT_CLOCK) != 0u && !allow_clock) {
        return FLOW_STATUS_CAPABILITY_DENIED;
    }
    if ((caps & FLWC_BIT_FILESYSTEM) != 0u && !allow_filesystem) {
        return FLOW_STATUS_CAPABILITY_DENIED;
    }
    if ((caps & FLWC_BIT_STDIN) != 0u) {
        return FLOW_STATUS_UNSUPPORTED_CAP;
    }

    FlowEngineHandle *h = calloc(1, sizeof(*h));
    if (!h) return FLOW_STATUS_RUNTIME_ERROR;

    h->artifact = malloc(artifact_len);
    if (!h->artifact) {
        free(h);
        return FLOW_STATUS_RUNTIME_ERROR;
    }
    memcpy(h->artifact, artifact_ptr, artifact_len);
    h->artifact_len = artifact_len;
    h->capabilities = caps;
    h->project_root = dup_cstr(project_root ? project_root : ".");
    if (!h->project_root) {
        free(h->artifact);
        free(h);
        return FLOW_STATUS_RUNTIME_ERROR;
    }
    h->allow_stdout = allow_stdout;
    h->allow_stderr = allow_stderr;
    h->allow_clock = allow_clock;
    h->allow_filesystem = allow_filesystem;
    h->step_budget = step_budget == 0u ? 1000000u : step_budget;
    h->last_error[0] = '\0';

    *out_handle = h;
    return FLOW_STATUS_OK;
}

FlowCStatus flow_engine_call_main(
    FlowEngineHandle *handle,
    FlowCBuffer *out_stdout,
    FlowCBuffer *out_stderr
) {
    if (!handle || !out_stdout || !out_stderr) {
        return FLOW_STATUS_NULL_POINTER;
    }
    out_stdout->ptr = NULL;
    out_stdout->len = 0;
    out_stdout->cap = 0;
    out_stderr->ptr = NULL;
    out_stderr->len = 0;
    out_stderr->cap = 0;
    handle->last_error[0] = '\0';

    char flowc_bin[1024];
    if (!resolve_flowc(flowc_bin, sizeof(flowc_bin))) {
        set_err(handle, "active self-hosted flowc binary not found (set FLOW_BIN_DIR or FLOWC_BIN)");
        return FLOW_STATUS_RUNTIME_ERROR;
    }

    char tmp_path[] = "/tmp/flow_ffi_XXXXXX";
    int fd = mkstemp(tmp_path);
    if (fd < 0) {
        set_err(handle, "failed to create temporary artifact file");
        return FLOW_STATUS_RUNTIME_ERROR;
    }
    size_t written = 0;
    while (written < handle->artifact_len) {
        ssize_t w = write(fd, handle->artifact + written, handle->artifact_len - written);
        if (w <= 0) {
            close(fd);
            unlink(tmp_path);
            set_err(handle, "failed to write temporary artifact");
            return FLOW_STATUS_RUNTIME_ERROR;
        }
        written += (size_t)w;
    }
    close(fd);

    char tmp_elf[] = "/tmp/flow_ffi_elf_XXXXXX";
    int efd = mkstemp(tmp_elf);
    if (efd < 0) {
        unlink(tmp_path);
        set_err(handle, "failed to create temporary executable file");
        return FLOW_STATUS_RUNTIME_ERROR;
    }
    close(efd);

    /* Compile FLWC v1/v2 artifact -> native W^X ELF64 via active self-hosted flowc */
    pid_t cpid = fork();
    if (cpid < 0) {
        unlink(tmp_path); unlink(tmp_elf);
        set_err(handle, "fork() failed for flowc emit");
        return FLOW_STATUS_RUNTIME_ERROR;
    }
    if (cpid == 0) {
        int devnull = open("/dev/null", O_WRONLY);
        if (devnull >= 0) { dup2(devnull, STDOUT_FILENO); dup2(devnull, STDERR_FILENO); close(devnull); }
        char *cenv[] = { "PATH=/usr/bin:/bin", NULL };
        char *cargv[] = { flowc_bin, "emit", tmp_path, tmp_elf, NULL };
        execve(flowc_bin, cargv, cenv);
        _exit(127);
    }
    int cstat = 0;
    while (waitpid(cpid, &cstat, 0) < 0 && errno == EINTR) {}
    unlink(tmp_path);
    if (!WIFEXITED(cstat) || WEXITSTATUS(cstat) != 0) {
        unlink(tmp_elf);
        set_err(handle, "flowc emit failed to compile FLWC artifact");
        return FLOW_STATUS_DECODE_ERROR;
    }

    int out_pipe[2] = {-1, -1};
    int err_pipe[2] = {-1, -1};
    if (pipe(out_pipe) != 0 || pipe(err_pipe) != 0) {
        if (out_pipe[0] >= 0) { close(out_pipe[0]); close(out_pipe[1]); }
        if (err_pipe[0] >= 0) { close(err_pipe[0]); close(err_pipe[1]); }
        unlink(tmp_elf);
        set_err(handle, "pipe() failed");
        return FLOW_STATUS_RUNTIME_ERROR;
    }

    pid_t pid = fork();
    if (pid < 0) {
        close(out_pipe[0]); close(out_pipe[1]);
        close(err_pipe[0]); close(err_pipe[1]);
        unlink(tmp_elf);
        set_err(handle, "fork() failed");
        return FLOW_STATUS_RUNTIME_ERROR;
    }

    if (pid == 0) {
        dup2(out_pipe[1], STDOUT_FILENO);
        dup2(err_pipe[1], STDERR_FILENO);
        close(out_pipe[0]); close(out_pipe[1]);
        close(err_pipe[0]); close(err_pipe[1]);
        int devnull = open("/dev/null", O_RDONLY);
        if (devnull >= 0) { dup2(devnull, STDIN_FILENO); close(devnull); }
        if (handle->project_root && chdir(handle->project_root) != 0) {
            _exit(126);
        }
        char budget_env[64];
        snprintf(budget_env, sizeof(budget_env), "FLOW_MAX_STEPS=%zu", handle->step_budget);
        char *envp[] = {
            "PATH=/usr/bin:/bin",
            budget_env,
            "FLOW_CONFINE_ABS=1",
            NULL
        };
        char *argv[] = { tmp_elf, NULL };
        execve(tmp_elf, argv, envp);
        _exit(127);
    }

    close(out_pipe[1]);
    close(err_pipe[1]);

    struct pollfd pfds[2];
    pfds[0].fd = out_pipe[0]; pfds[0].events = POLLIN;
    pfds[1].fd = err_pipe[0]; pfds[1].events = POLLIN;
    int open_fds = 2;
    uint8_t chunk[4096];

    while (open_fds > 0) {
        int pr = poll(pfds, 2, 10000);
        if (pr <= 0) break;
        for (int i = 0; i < 2; i++) {
            if (pfds[i].fd < 0) continue;
            if (pfds[i].revents & (POLLIN | POLLHUP | POLLERR)) {
                ssize_t r = read(pfds[i].fd, chunk, sizeof(chunk));
                if (r > 0) {
                    FlowCBuffer *dst = (i == 0) ? out_stdout : out_stderr;
                    if (!buf_append(dst, chunk, (size_t)r)) {
                        set_err(handle, "output buffer cap exceeded");
                    }
                } else {
                    close(pfds[i].fd);
                    pfds[i].fd = -1;
                    open_fds--;
                }
            }
        }
    }
    if (pfds[0].fd >= 0) close(pfds[0].fd);
    if (pfds[1].fd >= 0) close(pfds[1].fd);

    int status = 0;
    while (waitpid(pid, &status, 0) < 0 && errno == EINTR) {}
    unlink(tmp_elf);

    if (!WIFEXITED(status)) {
        set_err(handle, "runtime terminated abnormally");
        return FLOW_STATUS_RUNTIME_ERROR;
    }
    int code = WEXITSTATUS(status);
    if (code == 98) {
        set_err(handle, "execution step budget exceeded");
        return FLOW_STATUS_BUDGET_EXCEEDED;
    }
    if (code == 99) {
        set_err(handle, "memory quota exceeded");
        return FLOW_STATUS_BUDGET_EXCEEDED;
    }
    if (code != 0) {
        if (out_stderr->ptr && out_stderr->len > 0) {
            set_err(handle, (const char *)out_stderr->ptr);
        } else {
            char msg[64];
            snprintf(msg, sizeof(msg), "runtime error (exit %d)", code);
            set_err(handle, msg);
        }
        return FLOW_STATUS_RUNTIME_ERROR;
    }

    return FLOW_STATUS_OK;
}

const char *flow_engine_last_error(const FlowEngineHandle *handle) {
    if (!handle) return "";
    return handle->last_error;
}

void flow_buffer_free(FlowCBuffer buffer) {
    free(buffer.ptr);
}

void flow_engine_free(FlowEngineHandle *handle) {
    if (!handle) return;
    free(handle->artifact);
    free(handle->project_root);
    free(handle);
}
