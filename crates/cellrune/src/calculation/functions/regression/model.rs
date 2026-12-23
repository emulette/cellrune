use super::super::super::value::ErrorKind;
use super::super::linear_algebra::{DenseMatrix, LeastSquaresSolution, solve_least_squares};
use super::super::moments::NumericMoments;
use super::input::{NormalizedPredictionInput, NormalizedRegressionInput};

#[derive(Debug, Clone)]
pub(super) struct RegressionModel {
    pub(super) slopes: Vec<f64>,
    pub(super) intercept: f64,
    pub(super) active_slopes: Vec<bool>,
    predictor_centers: Vec<Center>,
    response_center: Center,
    pub(super) slope_standard_errors: Vec<Result<f64, ErrorKind>>,
    pub(super) intercept_standard_error: Result<f64, ErrorKind>,
    pub(super) r_squared: Result<f64, ErrorKind>,
    pub(super) standard_error_y: Result<f64, ErrorKind>,
    pub(super) f_statistic: Result<f64, ErrorKind>,
    pub(super) degrees_of_freedom: usize,
    pub(super) regression_sum_squares: f64,
    pub(super) residual_sum_squares: f64,
}

/// The mean of a predictor or of the response, as the sum of two numbers. A model with an intercept
/// is fitted to the distances from the means, so predictors such as dates, whose values are large
/// beside their spread, keep their digits. A model without one has every center at 0.
#[derive(Debug, Clone, Copy, Default)]
struct Center {
    mean: f64,
    /// What rounding left out of `mean`.
    rest: f64,
}

impl Center {
    fn of(values: impl Iterator<Item = f64> + Clone) -> Self {
        let mean = running_mean(values.clone());
        let rest = running_mean(values.map(|value| value - mean));
        Self { mean, rest }
    }

    fn distance(self, value: f64) -> f64 {
        (value - self.mean) - self.rest
    }

    fn value(self) -> f64 {
        self.mean + self.rest
    }
}

/// The mean, which is exact for equal values, so that a constant predictor has only distances of 0.
fn running_mean(values: impl Iterator<Item = f64>) -> f64 {
    values.zip(1_u32..).fold(0.0, |mean, (value, count)| {
        mean + (value - mean) / f64::from(count)
    })
}

pub(super) fn fit(
    known: &NormalizedRegressionInput,
    include_intercept: bool,
    logarithmic: bool,
    mut charge_work: impl FnMut(u64) -> Result<(), ErrorKind>,
) -> Result<RegressionModel, ErrorKind> {
    let response = if logarithmic {
        known
            .response
            .iter()
            .map(|value| {
                if *value > 0.0 {
                    Ok(value.ln())
                } else {
                    Err(ErrorKind::Num)
                }
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        known.response.clone()
    };
    let predictor = |variable: usize| {
        known
            .predictors
            .iter()
            .copied()
            .skip(variable)
            .step_by(known.variables)
    };
    let (predictor_centers, response_center) = if include_intercept {
        charge_work(known.predictors.len() as u64)?;
        (
            (0..known.variables)
                .map(|variable| Center::of(predictor(variable)))
                .collect(),
            Center::of(response.iter().copied()),
        )
    } else {
        (vec![Center::default(); known.variables], Center::default())
    };
    let centered = known
        .predictors
        .iter()
        .zip(predictor_centers.iter().cycle())
        .map(|(value, center)| center.distance(*value))
        .collect::<Vec<_>>();
    if centered.iter().any(|value| !value.is_finite()) {
        return Err(ErrorKind::Num);
    }
    let design = DenseMatrix::new(known.samples, known.variables, centered.clone())?;
    let response = response
        .iter()
        .map(|value| response_center.distance(*value))
        .collect::<Vec<_>>();
    let solution = solve_least_squares(design, response.clone(), &mut charge_work)?;
    materialize_model(
        &Centered {
            predictors: centered,
            predictor_centers,
            response,
            response_center,
        },
        solution,
        include_intercept,
        &mut charge_work,
    )
}

/// The observations as distances from their centers.
struct Centered {
    predictors: Vec<f64>,
    predictor_centers: Vec<Center>,
    response: Vec<f64>,
    response_center: Center,
}

pub(super) fn predict(
    model: &RegressionModel,
    input: &NormalizedPredictionInput,
    logarithmic: bool,
    mut charge_work: impl FnMut(u64) -> Result<(), ErrorKind>,
) -> Result<Vec<f64>, ErrorKind> {
    if input.predictors.len() != input.samples * model.slopes.len() {
        return Err(ErrorKind::Ref);
    }
    let mut predictions = Vec::with_capacity(input.samples);
    for sample in 0..input.samples {
        let start = sample * model.slopes.len();
        let mut prediction = model.response_center.rest;
        for (variable, slope) in model.slopes.iter().enumerate() {
            let value = input.predictors[start + variable];
            prediction += model.predictor_centers[variable].distance(value) * slope;
        }
        prediction += model.response_center.mean;
        if logarithmic {
            prediction = prediction.exp();
        }
        if !prediction.is_finite() {
            return Err(ErrorKind::Num);
        }
        predictions.push(prediction);
        charge_work((model.slopes.len() + 1) as u64)?;
    }
    Ok(predictions)
}

fn materialize_model(
    known: &Centered,
    solution: LeastSquaresSolution,
    include_intercept: bool,
    charge_work: &mut impl FnMut(u64) -> Result<(), ErrorKind>,
) -> Result<RegressionModel, ErrorKind> {
    let slopes = solution.coefficients.clone();
    let variables = slopes.len();
    let samples = known.response.len();
    let predictor_means = known
        .predictor_centers
        .iter()
        .map(|center| center.value())
        .collect::<Vec<_>>();
    let intercept = predictor_means
        .iter()
        .zip(&slopes)
        .fold(known.response_center.value(), |intercept, (mean, slope)| {
            intercept - mean * slope
        });
    let rank = solution.rank + usize::from(include_intercept);

    let mut residuals = Vec::with_capacity(samples);
    for (sample, actual) in known.response.iter().copied().enumerate() {
        let mut fitted = 0.0;
        for (variable, slope) in slopes.iter().copied().enumerate() {
            fitted += known.predictors[sample * variables + variable] * slope;
        }
        residuals.push(actual - fitted);
    }
    let residual_moments = NumericMoments::collect_with_work(residuals, || charge_work(1))?;
    let response_moments =
        NumericMoments::collect_with_work(known.response.iter().copied(), || charge_work(1))?;
    let total_sum_squares = if include_intercept {
        response_moments.second_moment()
    } else {
        response_moments.sum_squares_about_zero()?
    };
    let raw_residual = residual_moments.sum_squares_about_zero()?;
    // Residuals of an exact fit keep the rounding of the responses themselves, about EPSILON² Σy²,
    // so the floor follows the response scale instead of a fixed magnitude. EPSILON Σy² is summed
    // in scaled terms so that a Σy² past the double range does not fail the fit; past even that
    // scale the floor gives way to the total sum of squares.
    let scaled_mean =
        f64::EPSILON.sqrt() * (known.response_center.mean + response_moments.mean()?);
    let rounding_floor = f64::EPSILON * response_moments.second_moment()
        + response_moments.count() as f64 * scaled_mean * scaled_mean;
    let rounding_floor = if rounding_floor.is_finite() {
        rounding_floor
    } else {
        0.0
    };
    let exact_fit_threshold = f64::EPSILON * 64.0 * total_sum_squares.max(rounding_floor);
    let residual_sum_squares = if raw_residual <= exact_fit_threshold {
        0.0
    } else {
        raw_residual
    };
    let regression_sum_squares = (total_sum_squares - residual_sum_squares).max(0.0);
    let degrees_of_freedom = samples.saturating_sub(rank);
    let mean_squared_error: Result<f64, ErrorKind> = if degrees_of_freedom == 0 {
        Err(ErrorKind::Num)
    } else {
        Ok(residual_sum_squares / degrees_of_freedom as f64)
    };
    let standard_error_y = mean_squared_error.map(f64::sqrt);
    let r_squared = if total_sum_squares > 0.0 {
        Ok((regression_sum_squares / total_sum_squares).clamp(0.0, 1.0))
    } else if residual_sum_squares == 0.0 {
        Ok(1.0)
    } else {
        Err(ErrorKind::Num)
    };
    let f_statistic = match (solution.rank, mean_squared_error) {
        (0, _) | (_, Err(_)) => Err(ErrorKind::Num),
        (_, Ok(0.0)) => Err(ErrorKind::Num),
        (model_degrees, Ok(error)) => {
            let value = regression_sum_squares / model_degrees as f64 / error;
            if value.is_finite() {
                Ok(value)
            } else {
                Err(ErrorKind::Num)
            }
        }
    };
    let slope_standard_errors = (0..variables)
        .map(|index| {
            if !solution.active[index] {
                Ok(0.0)
            } else {
                mean_squared_error
                    .and_then(|error| finite_sqrt(error * solution.coefficient_covariance(index)))
            }
        })
        .collect();
    let intercept_standard_error = if include_intercept {
        // The mean of the response varies on its own, and the slopes carry their variation over the
        // distance of the predictors' means from 0.
        let covariance = (samples as f64).recip() + solution.covariance(&predictor_means);
        mean_squared_error.and_then(|error| finite_sqrt(error * covariance))
    } else {
        Err(ErrorKind::NA)
    };
    Ok(RegressionModel {
        slopes,
        intercept,
        active_slopes: solution.active,
        predictor_centers: known.predictor_centers.clone(),
        response_center: known.response_center,
        slope_standard_errors,
        intercept_standard_error,
        r_squared,
        standard_error_y,
        f_statistic,
        degrees_of_freedom,
        regression_sum_squares,
        residual_sum_squares,
    })
}

fn finite_sqrt(value: f64) -> Result<f64, ErrorKind> {
    let result = value.max(0.0).sqrt();
    if result.is_finite() {
        Ok(result)
    } else {
        Err(ErrorKind::Num)
    }
}
