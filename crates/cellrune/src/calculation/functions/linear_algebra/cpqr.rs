use super::super::super::value::ErrorKind;
use super::DenseMatrix;

/// The part of a column independent of the chosen ones, relative to the whole column, up to which
/// the column depends on them: the square root of 2^-41. Windows Excel 16.0.20326 changes over
/// between the squares 4.49e-13 and 4.62e-13, for 5 through 40 observations and with or without an
/// intercept.
const DEPENDENT_REST: f64 = std::f64::consts::FRAC_1_SQRT_2 / 1_048_576.0;

#[derive(Debug, Clone)]
pub(in crate::calculation::functions) struct LeastSquaresSolution {
    pub(in crate::calculation::functions) coefficients: Vec<f64>,
    pub(in crate::calculation::functions) active: Vec<bool>,
    pub(in crate::calculation::functions) rank: usize,
    /// One row of `rank` numbers for each column: the matrix whose product with its transpose is
    /// the inverse of the normal matrix. The row of an inactive column is zero.
    covariance_root: Vec<f64>,
}

impl LeastSquaresSolution {
    /// The variance of the coefficients combined with `weights`, in units of the residual
    /// variance.
    pub(in crate::calculation::functions) fn covariance(&self, weights: &[f64]) -> f64 {
        (0..self.rank)
            .map(|index| {
                let combined = weights
                    .iter()
                    .zip(self.covariance_root.chunks_exact(self.rank))
                    .map(|(weight, row)| weight * row[index])
                    .sum::<f64>();
                combined * combined
            })
            .sum()
    }

    /// The variance of one coefficient, in units of the residual variance.
    pub(in crate::calculation::functions) fn coefficient_covariance(&self, column: usize) -> f64 {
        self.covariance_root
            .chunks_exact(self.rank.max(1))
            .nth(column)
            .map_or(0.0, |row| row.iter().map(|value| value * value).sum())
    }
}

/// Fits `response` to the columns of `design` by QR with column pivoting.
///
/// Of columns that depend on each other, those with the larger part independent of the columns
/// already chosen stay, and the later one of equals, as Excel keeps them in `LINEST`.
pub(in crate::calculation::functions) fn solve_least_squares(
    mut design: DenseMatrix,
    mut response: Vec<f64>,
    mut charge_work: impl FnMut(u64) -> Result<(), ErrorKind>,
) -> Result<LeastSquaresSolution, ErrorKind> {
    if response.len() != design.rows() || response.iter().any(|value| !value.is_finite()) {
        return Err(ErrorKind::Value);
    }
    let rows = design.rows();
    let cols = design.cols();
    let factor_count = rows.min(cols);
    let mut scales = vec![1.0; cols];
    let mut original_columns = (0..cols).collect::<Vec<_>>();
    for (col, scale) in scales.iter_mut().enumerate() {
        charge_work(rows as u64)?;
        *scale = column_norm(&design, col, 0);
        if *scale > 0.0 {
            for row in 0..rows {
                design.set(row, col, design.get(row, col) / *scale);
            }
        }
    }

    let mut reflector = vec![0.0; rows];
    let mut rank = 0;
    for pivot in 0..factor_count {
        let mut selection: Option<Pivot> = None;
        for col in pivot..cols {
            let norm = column_norm(&design, col, pivot);
            if norm <= DEPENDENT_REST {
                continue;
            }
            let candidate = Pivot {
                col,
                norm,
                rest: norm * scales[col],
                original: original_columns[col],
            };
            if selection
                .as_ref()
                .is_none_or(|selected| candidate.precedes(selected))
            {
                selection = Some(candidate);
            }
        }
        charge_product(&mut charge_work, cols - pivot, rows - pivot)?;
        let Some(Pivot {
            col: selected,
            norm: selected_norm,
            ..
        }) = selection
        else {
            break;
        };
        rank += 1;
        design.swap_cols(pivot, selected);
        scales.swap(pivot, selected);
        original_columns.swap(pivot, selected);

        let diagonal = design.get(pivot, pivot);
        let alpha = if diagonal >= 0.0 {
            -selected_norm
        } else {
            selected_norm
        };
        reflector[pivot] = diagonal - alpha;
        for (row, value) in reflector.iter_mut().enumerate().take(rows).skip(pivot + 1) {
            *value = design.get(row, pivot);
        }
        let reflector_norm = stable_norm(reflector[pivot..].iter().copied());
        if reflector_norm == 0.0 || !reflector_norm.is_finite() {
            return Err(ErrorKind::Num);
        }
        for value in &mut reflector[pivot..] {
            *value /= reflector_norm;
        }
        for col in pivot..cols {
            let mut projection = 0.0;
            for (row, reflector_value) in
                reflector.iter().copied().enumerate().take(rows).skip(pivot)
            {
                projection += reflector_value * design.get(row, col);
            }
            for (row, reflector_value) in
                reflector.iter().copied().enumerate().take(rows).skip(pivot)
            {
                let next = design.get(row, col) - 2.0 * reflector_value * projection;
                if !next.is_finite() {
                    return Err(ErrorKind::Num);
                }
                design.set(row, col, next);
            }
        }
        let mut response_projection = 0.0;
        for (reflector_value, response_value) in reflector[pivot..]
            .iter()
            .copied()
            .zip(response[pivot..].iter().copied())
        {
            response_projection += reflector_value * response_value;
        }
        for (response_value, reflector_value) in response[pivot..]
            .iter_mut()
            .zip(reflector[pivot..].iter().copied())
        {
            *response_value -= 2.0 * reflector_value * response_projection;
            if !response_value.is_finite() {
                return Err(ErrorKind::Num);
            }
        }
        design.set(pivot, pivot, alpha);
        for row in (pivot + 1)..rows {
            design.set(row, pivot, 0.0);
        }
        charge_product(&mut charge_work, cols - pivot + 1, rows - pivot)?;
    }

    let mut permuted_coefficients = vec![0.0; cols];
    for row in (0..rank).rev() {
        let mut value = response[row];
        for (col, coefficient) in permuted_coefficients
            .iter()
            .copied()
            .enumerate()
            .take(rank)
            .skip(row + 1)
        {
            value -= design.get(row, col) * coefficient;
        }
        permuted_coefficients[row] = value / design.get(row, row);
    }
    charge_product(&mut charge_work, rank, rank)?;

    let mut inverse = vec![0.0; rank.checked_mul(rank).ok_or(ErrorKind::Num)?];
    for output_col in 0..rank {
        for row in (0..=output_col).rev() {
            let mut value = if row == output_col { 1.0 } else { 0.0 };
            for col in (row + 1)..=output_col {
                value -= design.get(row, col) * inverse[col * rank + output_col];
            }
            inverse[row * rank + output_col] = value / design.get(row, row);
        }
    }
    let rank_u64 = u64::try_from(rank).map_err(|_| ErrorKind::Num)?;
    let square = rank_u64.checked_mul(rank_u64).ok_or(ErrorKind::Num)?;
    let covariance_work = square
        .checked_mul(rank_u64)
        .and_then(|value| value.checked_add(square))
        .ok_or(ErrorKind::Num)?;
    charge_work(covariance_work)?;

    let mut coefficients = vec![0.0; cols];
    let mut active = vec![false; cols];
    let mut covariance_root = vec![0.0; cols.checked_mul(rank).ok_or(ErrorKind::Num)?];
    for permuted in 0..cols {
        let original = original_columns[permuted];
        if permuted < rank {
            coefficients[original] = permuted_coefficients[permuted] / scales[permuted];
        }
        active[original] = permuted < rank;
        for index in permuted..rank {
            covariance_root[original * rank + index] =
                inverse[permuted * rank + index] / scales[permuted];
        }
    }
    let solution = LeastSquaresSolution {
        coefficients,
        active,
        rank,
        covariance_root,
    };
    if solution.coefficients.iter().any(|value| !value.is_finite())
        || (0..cols).any(|column| !solution.coefficient_covariance(column).is_finite())
    {
        return Err(ErrorKind::Num);
    }
    Ok(solution)
}

/// A column that can be chosen next.
struct Pivot {
    col: usize,
    /// The norm of its rest, independent of the chosen columns, relative to the whole column.
    norm: f64,
    rest: f64,
    original: usize,
}

impl Pivot {
    /// Equal rests may differ by rounding.
    const TIE: f64 = 1e-12;

    fn precedes(&self, selected: &Self) -> bool {
        if (self.rest - selected.rest).abs() <= Self::TIE * selected.rest {
            self.original > selected.original
        } else {
            self.rest > selected.rest
        }
    }
}

fn column_norm(matrix: &DenseMatrix, col: usize, row_start: usize) -> f64 {
    stable_norm((row_start..matrix.rows()).map(|row| matrix.get(row, col)))
}

fn stable_norm(values: impl IntoIterator<Item = f64>) -> f64 {
    values
        .into_iter()
        .fold(0.0_f64, |norm, value| norm.hypot(value))
}

fn charge_product(
    charge_work: &mut impl FnMut(u64) -> Result<(), ErrorKind>,
    left: usize,
    right: usize,
) -> Result<(), ErrorKind> {
    let left = u64::try_from(left).map_err(|_| ErrorKind::Num)?;
    let right = u64::try_from(right).map_err(|_| ErrorKind::Num)?;
    charge_work(left.checked_mul(right).ok_or(ErrorKind::Num)?)
}

#[cfg(test)]
mod tests {
    use super::super::DenseMatrix;
    use super::solve_least_squares;

    #[test]
    fn cpqr_solves_a_linear_model() {
        let matrix = DenseMatrix::new(4, 2, vec![1.0, 1.0, 2.0, 1.0, 3.0, 1.0, 4.0, 1.0]).unwrap();
        let solved = solve_least_squares(matrix, vec![5.0, 7.0, 9.0, 11.0], |_| Ok(())).unwrap();
        assert_eq!(solved.rank, 2);
        assert!((solved.coefficients[0] - 2.0).abs() < 1e-12);
        assert!((solved.coefficients[1] - 3.0).abs() < 1e-12);
    }

    #[test]
    fn rank_deficient_columns_are_removed_deterministically() {
        let matrix =
            DenseMatrix::new(3, 3, vec![1.0, 2.0, 1.0, 2.0, 4.0, 1.0, 3.0, 6.0, 1.0]).unwrap();
        let solved = solve_least_squares(matrix, vec![3.0, 5.0, 7.0], |_| Ok(())).unwrap();
        assert_eq!(solved.rank, 2);
        assert_eq!(solved.active, vec![false, true, true]);
    }

    #[test]
    fn cpqr_rank_tolerance_removes_a_tiny_residual_column() {
        let matrix = DenseMatrix::new(
            4,
            3,
            vec![
                1.0, 1.0, 1.0, 0.0, 1.0e-20, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0,
            ],
        )
        .unwrap();
        let solved = solve_least_squares(matrix, vec![2.0, 1.0, 1.0, 1.0], |_| Ok(())).unwrap();
        assert_eq!(solved.rank, 2);
        assert_eq!(solved.active, vec![false, true, true]);
    }
}
