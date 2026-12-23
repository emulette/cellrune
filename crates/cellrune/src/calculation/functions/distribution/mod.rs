use super::super::ast::Expr;
use super::super::eval::{Engine, EvalContext};
use super::super::value::{ErrorKind, Value};
use super::kernel::DistributionFunction;

mod beta;
mod binomial;
mod confidence;
pub(in crate::calculation::functions) mod f;
pub(in crate::calculation::functions) mod gamma;
mod hypergeometric;
mod normal;
pub(in crate::calculation::functions) mod t;
mod weibull;

pub(super) fn call(
    engine: &Engine<'_>,
    context: EvalContext<'_>,
    function: DistributionFunction,
    args: &[Expr],
) -> Value {
    match function {
        DistributionFunction::NormInv => normal::normal_inverse(engine, context, args),
        DistributionFunction::NormSInv => normal::normal_standard_inverse(engine, context, args),
        DistributionFunction::LogNormDist => {
            normal::lognormal_distribution(engine, context, args, false)
        }
        DistributionFunction::LogNormDistLegacy => {
            normal::lognormal_distribution(engine, context, args, true)
        }
        DistributionFunction::LogNormInv => normal::lognormal_inverse(engine, context, args),
        DistributionFunction::BetaDist => beta::beta_distribution(engine, context, args),
        DistributionFunction::BetaDistLegacy => {
            beta::beta_distribution_legacy(engine, context, args)
        }
        DistributionFunction::BetaInv => beta::beta_inverse(engine, context, args),
        DistributionFunction::BinomDist => binomial::binomial_distribution(engine, context, args),
        DistributionFunction::BinomDistRange => {
            binomial::binomial_distribution_range(engine, context, args)
        }
        DistributionFunction::BinomInv => binomial::binomial_inverse(engine, context, args),
        DistributionFunction::ChiSqDist => gamma::chi_square_distribution(engine, context, args),
        DistributionFunction::ChiSqDistRt => {
            gamma::chi_square_distribution_rt(engine, context, args)
        }
        DistributionFunction::ChiSqInv => gamma::chi_square_inverse(engine, context, args),
        DistributionFunction::ChiSqInvRt => gamma::chi_square_inverse_rt(engine, context, args),
        DistributionFunction::ConfidenceNorm => {
            confidence::confidence_normal(engine, context, args)
        }
        DistributionFunction::ConfidenceT => confidence::confidence_t(engine, context, args),
        DistributionFunction::FDist => f::f_distribution(engine, context, args),
        DistributionFunction::FDistRt => f::f_distribution_rt(engine, context, args),
        DistributionFunction::FInv => f::f_inverse(engine, context, args),
        DistributionFunction::FInvRt => f::f_inverse_rt(engine, context, args),
        DistributionFunction::Gamma => gamma::gamma(engine, context, args),
        DistributionFunction::GammaDist => gamma::gamma_distribution(engine, context, args),
        DistributionFunction::GammaInv => gamma::gamma_inverse(engine, context, args),
        DistributionFunction::GammaLnPrecise => gamma::log_gamma_precise(engine, context, args),
        DistributionFunction::HypgeomDist => {
            hypergeometric::hypergeometric_distribution(engine, context, args)
        }
        DistributionFunction::HypgeomDistLegacy => {
            hypergeometric::hypergeometric_distribution_legacy(engine, context, args)
        }
        DistributionFunction::NegBinomDist => {
            binomial::negative_binomial_distribution(engine, context, args)
        }
        DistributionFunction::NegBinomDistLegacy => {
            binomial::negative_binomial_distribution_legacy(engine, context, args)
        }
        DistributionFunction::TDist => t::t_distribution(engine, context, args),
        DistributionFunction::TDistRt => t::t_distribution_rt(engine, context, args),
        DistributionFunction::TDist2T => t::t_distribution_two_tail(engine, context, args),
        DistributionFunction::TInv => t::t_inverse(engine, context, args),
        DistributionFunction::TInv2T => t::t_inverse_two_tail(engine, context, args),
        DistributionFunction::TDists => t::tdist(engine, context, args),
        DistributionFunction::WeibullDist => weibull::weibull_distribution(engine, context, args),
    }
}

/// Distribution kernels return untraced finite numbers or an Excel error;
/// NaN and infinity never escape as cell values.
fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number)
    } else {
        Value::Error(ErrorKind::Num)
    }
}

/// Microsoft documents #N/A when an inverse-distribution search fails to
/// converge, except that BETA.INV was measured to give #NUM!. Domain violations are
/// rejected before the solve, so any non-budget failure out of the quantile
/// driver is by construction a convergence failure; engine resource errors
/// pass through unchanged.
fn quantile_solver_error(kind: ErrorKind) -> ErrorKind {
    match kind {
        ErrorKind::Num => ErrorKind::NA,
        kind => kind,
    }
}
