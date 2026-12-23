#include "flow_math.h"

#include <math.h>

int32_t flow_sqrt_f64(double input, double *output) {
    if (output == 0) {
        return FLOW_STATUS_NULL_OUTPUT;
    }
    if (!(input >= 0.0)) {
        return FLOW_STATUS_DOMAIN_ERROR;
    }

    *output = sqrt(input);
    return FLOW_STATUS_OK;
}
