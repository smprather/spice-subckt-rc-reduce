use rcreduce::star::{effective_resistances, solve};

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
