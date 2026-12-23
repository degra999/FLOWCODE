#ifndef FLOW_MATH_H
#define FLOW_MATH_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum flow_status {
    FLOW_STATUS_OK = 0,
    FLOW_STATUS_DOMAIN_ERROR = 1,
    FLOW_STATUS_NULL_OUTPUT = 2
};

int32_t flow_sqrt_f64(double input, double *output);

#ifdef __cplusplus
}
#endif

#endif
