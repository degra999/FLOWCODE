use std::mem::MaybeUninit;

const FLOW_STATUS_OK: i32 = 0;
const FLOW_STATUS_DOMAIN_ERROR: i32 = 1;
const FLOW_STATUS_NULL_OUTPUT: i32 = 2;

#[link(name = "flow_math", kind = "dylib")]
unsafe extern "C" {
    fn flow_sqrt_f64(input: f64, output: *mut f64) -> i32;
}

#[derive(Debug, PartialEq)]
enum SqrtError {
    Domain,
    NullOutput,
    UnknownStatus(i32),
}

fn checked_sqrt(input: f64) -> Result<f64, SqrtError> {
    let mut output = MaybeUninit::uninit();
    // The local output pointer is valid and writable for the duration of this call.
    let status = unsafe { flow_sqrt_f64(input, output.as_mut_ptr()) };
    match status {
        FLOW_STATUS_OK => {
            // The C contract initializes output before returning FLOW_STATUS_OK.
            Ok(unsafe { output.assume_init() })
        }
        FLOW_STATUS_DOMAIN_ERROR => Err(SqrtError::Domain),
        FLOW_STATUS_NULL_OUTPUT => Err(SqrtError::NullOutput),
        other => Err(SqrtError::UnknownStatus(other)),
    }
}

fn main() {
    match checked_sqrt(81.0) {
        Ok(value) => println!("{value}"),
        Err(error) => {
            eprintln!("sqrt failed: {error:?}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_the_c_math_library_and_returns_the_result() {
        assert_eq!(checked_sqrt(81.0), Ok(9.0));
    }

    #[test]
    fn maps_domain_errors_without_reading_uninitialized_output() {
        assert_eq!(checked_sqrt(-1.0), Err(SqrtError::Domain));
        assert_eq!(checked_sqrt(f64::NAN), Err(SqrtError::Domain));
    }

    #[test]
    fn c_api_rejects_a_null_output_pointer() {
        let status = unsafe { flow_sqrt_f64(81.0, std::ptr::null_mut()) };
        assert_eq!(status, FLOW_STATUS_NULL_OUTPUT);
    }
}
