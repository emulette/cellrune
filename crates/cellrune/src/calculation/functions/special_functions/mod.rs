//! Pure numeric kernels shared by the probability-distribution evaluators.
//!
//! Every branch-selection, termination, underflow and solver-tolerance rule
//! for this module lives in the constants below. Each unbounded loop charges
//! work through a caller-supplied callback before it runs another step.

pub(in crate::calculation::functions) mod bessel;
#[cfg(test)]
mod bessel_reference_tests;
mod binomial;
mod double_double;
mod incomplete_beta;
mod incomplete_gamma;
mod inverse;
mod large_shape_gamma;
mod log_binomial;
mod log_gamma;
mod normal;

pub(super) use binomial::{
    binomial_pmf, binomial_pmf_sum, negative_binomial_cdf, negative_binomial_pmf,
    smallest_binomial_quantile,
};
pub(super) use incomplete_beta::{
    beta_density_exponent, beta_pair, ln_beta, regularized_incomplete_beta,
    regularized_incomplete_beta_lower, regularized_incomplete_beta_upper,
};
pub(super) use incomplete_gamma::{
    regularized_gamma_p, regularized_gamma_p_from_log, regularized_gamma_q,
};
pub(super) use inverse::{DomainPolicy, invert_monotone_cdf};
pub(super) use large_shape_gamma::{LARGE_SHAPE, gamma_density_large_shape};
pub(super) use log_gamma::{ln_gamma, signed_gamma};
pub(super) use normal::{
    standard_normal_density, standard_normal_inverse, standard_normal_lower, standard_normal_upper,
};

use super::super::value::ErrorKind;

/// Log-space rounding can leave a probability a few ULP outside [0, 1];
/// clamping keeps every reported value a probability.
pub(super) fn bounded_probability(value: f64) -> Result<f64, ErrorKind> {
    if value.is_finite() {
        Ok(value.clamp(0.0, 1.0))
    } else {
        Err(ErrorKind::Num)
    }
}

/// Relative termination threshold for the incomplete-gamma series and
/// continued-fraction refinements.
const CONVERGENCE_EPSILON: f64 = f64::EPSILON;

/// Hard cap on refinement steps for one series or continued-fraction
/// evaluation. Both need on the order of 8.6·√a steps when x is near a, under
/// a thousand below [`large_shape_gamma::LARGE_SHAPE`], where the quadrature
/// takes over, so only an evaluation that does not converge reaches the cap.
/// Every step still charges the caller-supplied work budget and polls
/// cancellation through it.
const MAX_REFINEMENT_ITERATIONS: u32 = 100_000;

/// Modified-Lentz floor that keeps continued-fraction denominators away from
/// zero without disturbing converged digits.
const LENTZ_TINY: f64 = f64::MIN_POSITIVE / f64::EPSILON;

/// ln(f64::MIN_POSITIVE): a log-space prefactor below this underflows exp(),
/// so the affected tail probability is reported as exactly zero.
const LN_UNDERFLOW_LIMIT: f64 = -708.3964185322641;

/// Geometric bracket steps that cover the full finite f64 exponent range in
/// both directions before the search is declared impossible.
const MAX_BRACKET_STEPS: u32 = 1_100;

/// Safeguarded solver iterations; alternating with bisection halves the
/// bracket at least every other step, so a convergent problem always finishes
/// within this cap.
const MAX_SOLVER_ITERATIONS: u32 = 256;

/// The solver stops only when the bracket width and the probability residual
/// both meet their tolerances. The width has only a relative one, because the
/// quantile of a small probability can be as small as any f64.
const SOLVER_X_RELATIVE_TOLERANCE: f64 = 4.0 * f64::EPSILON;
const SOLVER_P_ABSOLUTE_TOLERANCE: f64 = 1e-16;
const SOLVER_P_RELATIVE_TOLERANCE: f64 = 1e-9;

/// A quantile bracket locked on the f64 grid (adjacent floats) accepts the
/// closer endpoint only while its probability residual, relative to the target,
/// stays under this ceiling. The rounding of the CDF leaves a residual that
/// grows with the shape, about 1e-16·df, or 1e-6 at 1e10 degrees of freedom. A
/// CDF that steps across the target within one ULP leaves one of about 0.5, and
/// the solve must fail.
const SOLVER_P_GRID_CEILING: f64 = 1e-4;
