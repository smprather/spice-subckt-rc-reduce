/// Inverts a square matrix with Gauss-Jordan elimination and partial pivoting.
fn invert(matrix: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let count = matrix.len();
    if matrix.iter().any(|row| row.len() != count) {
        return None;
    }
    let mut work: Vec<Vec<f64>> = matrix
        .iter()
        .enumerate()
        .map(|(row, values)| {
            let mut line = values.clone();
            line.extend((0..count).map(|column| if column == row { 1.0 } else { 0.0 }));
            line
        })
        .collect();
    for column in 0..count {
        let pivot = (column..count).max_by(|&left, &right| {
            work[left][column].abs().total_cmp(&work[right][column].abs())
        })?;
        if !work[pivot][column].is_finite() || work[pivot][column] == 0.0 {
            return None;
        }
        work.swap(column, pivot);
        let divisor = work[column][column];
        for value in &mut work[column] {
            *value /= divisor;
        }
        for row in 0..count {
            if row == column {
                continue;
            }
            let factor = work[row][column];
            if factor == 0.0 {
                continue;
            }
            for index in 0..2 * count {
                work[row][index] -= factor * work[column][index];
            }
        }
    }
    Some(work.into_iter().map(|row| row[count..].to_vec()).collect())
}

/// Solves `a x = b` for a square `a`, or returns `None` when it is singular.
pub fn solve(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    if b.len() != a.len() {
        return None;
    }
    let inverse = invert(a)?;
    Some(
        inverse
            .iter()
            .map(|row| row.iter().zip(b).map(|(value, rhs)| value * rhs).sum())
            .collect(),
    )
}

/// Effective resistance between every pair of terminals of a grounded
/// conductance matrix. Terminal 0 is the reference.
pub fn effective_resistances(conductance: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let count = conductance.len();
    if conductance.iter().any(|row| row.len() != count) {
        return None;
    }
    if count < 2 {
        return Some(vec![vec![0.0; count]; count]);
    }
    let size = count - 1;
    let mut block = vec![vec![0.0; size]; size];
    for (row, line) in block.iter_mut().enumerate() {
        for (column, value) in line.iter_mut().enumerate() {
            let entry = conductance[row + 1][column + 1];
            if !entry.is_finite() {
                return None;
            }
            *value = entry;
        }
    }
    let inverse = invert(&block)?;
    let impedance = |node: usize| {
        if node == 0 {
            0.0
        } else {
            inverse[node - 1][node - 1]
        }
    };
    let transfer = |left: usize, right: usize| {
        if left == 0 || right == 0 {
            0.0
        } else {
            inverse[left - 1][right - 1]
        }
    };
    let mut resistances = vec![vec![0.0; count]; count];
    for (left, row) in resistances.iter_mut().enumerate() {
        for (right, value) in row.iter_mut().enumerate() {
            if left == right {
                continue;
            }
            let resistance = impedance(left) + impedance(right) - 2.0 * transfer(left, right);
            if !resistance.is_finite() {
                return None;
            }
            *value = resistance;
        }
    }
    Some(resistances)
}
