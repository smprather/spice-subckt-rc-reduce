use rcreduce::star::{effective_resistances, fit_spokes, solve};

fn star_conductance(spokes: &[f64]) -> Vec<Vec<f64>> {
    let g: Vec<f64> = spokes.iter().map(|r| 1.0 / r).collect();
    let total: f64 = g.iter().sum();
    (0..g.len())
        .map(|i| {
            (0..g.len())
                .map(|j| {
                    let diagonal = if i == j { g[i] } else { 0.0 };
                    diagonal - g[i] * g[j] / total
                })
                .collect()
        })
        .collect()
}

#[test]
fn effective_resistances_match_a_three_spoke_star() {
    let r = effective_resistances(&star_conductance(&[10.0, 20.0, 30.0])).unwrap();
    assert!((r[0][1] - 30.0).abs() < 1e-9);
    assert!((r[0][2] - 40.0).abs() < 1e-9);
    assert!((r[1][2] - 50.0).abs() < 1e-9);
    assert_eq!(r[0][0], 0.0);
    assert!((r[0][1] - r[1][0]).abs() < 1e-12);
}

#[test]
fn solve_rejects_a_singular_matrix() {
    let matrix = vec![vec![1.0, 1.0], vec![1.0, 1.0]];
    assert!(solve(&matrix, &[1.0, 2.0]).is_none());
}

#[test]
fn effective_resistances_reject_a_floating_network() {
    let matrix = vec![vec![0.0, 0.0], vec![0.0, 0.0]];
    assert!(effective_resistances(&matrix).is_none());
}

#[test]
fn fit_spokes_is_exact_for_three_terminals() {
    let r = effective_resistances(&star_conductance(&[10.0, 20.0, 30.0])).unwrap();
    let (spokes, residual) = fit_spokes(&r);
    assert!((spokes[0] - 10.0).abs() < 1e-6);
    assert!((spokes[1] - 20.0).abs() < 1e-6);
    assert!((spokes[2] - 30.0).abs() < 1e-6);
    assert!(residual < 1e-9);
}

#[test]
fn fit_spokes_least_squares_a_square_and_reports_the_residual() {
    // Four corners of a square: adjacent pairs 7.5 ohm, opposite pairs 10 ohm.
    let r = vec![
        vec![0.0, 7.5, 10.0, 7.5],
        vec![7.5, 0.0, 7.5, 10.0],
        vec![10.0, 7.5, 0.0, 7.5],
        vec![7.5, 10.0, 7.5, 0.0],
    ];
    let (spokes, residual) = fit_spokes(&r);
    for spoke in &spokes {
        assert!((spoke - 4.0244).abs() < 1e-3, "{spokes:?}");
    }
    assert!((residual - 0.1951).abs() < 1e-3, "{residual}");
}

#[test]
fn fit_spokes_clamps_negative_spokes_to_zero() {
    // Terminal 0 is 1 ohm from everything while the rest are 10 ohm apart,
    // so the unconstrained fit wants a negative spoke.
    let r = vec![
        vec![0.0, 1.0, 1.0, 1.0],
        vec![1.0, 0.0, 10.0, 10.0],
        vec![1.0, 10.0, 0.0, 10.0],
        vec![1.0, 10.0, 10.0, 0.0],
    ];
    let (spokes, residual) = fit_spokes(&r);
    assert_eq!(spokes[0], 0.0);
    for spoke in &spokes[1..] {
        assert!((spoke - 1.153846).abs() < 1e-6, "{spokes:?}");
    }
    assert!((residual - 0.769231).abs() < 1e-6, "{residual}");
}
