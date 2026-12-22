//! The uniform-grid survey's statistics, calibration and CPU arms (`validation::survey`), which need no device.
//!
//! **Criteria**, written before the runs.
//! - `survey_statistics_by_hand`: two 8 × 8 surveys, class 1 left of column 4 against column 5, are apart by 8 of 64
//!   samples in each share, by no boundary texel, of any class or its own, and by the hand-counted gap in their decay
//!   times. Against an edge at column 8 (no boundary at all) every one of the 16 boundary texels is alone. Of three
//!   bands with the outer classes swapped, half the boundary texels are alone by class and none otherwise. Exactly.
//!   Control: the edge at column 6.
//! - `survey_table_is_committed`: the committed file is what the code writes, has a row for every case and size, and no
//!   threshold is under its measured noise or under 3 samples of what it counts. Control: one threshold halved.
//! - `survey_table_is_current`: the CPU's survey of the first case at 16 × 16 gives every share exactly the row's, and
//!   no class the row lacks: the calibration describes this march, and the CPU's march is the same on every machine.
//!   Control: the survey at half the horizon.
//! - `survey_f64_is_the_same_survey`: over `T = 4`, short enough that rounding has not grown, the f64 survey has the f32
//!   survey's class at all but 3 of 256 samples, at least 10 of which have decayed. Control: the f64 survey at `T = 1`.
//! - `survey_sees_who_is_where`, `survey_sees_whose_id_is_whose`: for each case at 16 × 16, the CPU's f32 survey at
//!   another copy's offsets stands in the GPU's place and no line is UNEXPLAINED. Controls: the survey at the centres
//!   upside down, and with bodies 0 and 1 swapped in its classes. Each leaves the shares and the plain boundary count
//!   within their thresholds, and must make the boundary by class, alone, UNEXPLAINED.

use std::path::{Path, PathBuf};

use engine::field::{Cpu, Outcome};
use validation::gate::survey::{read, render, FILE, SIZES};
use validation::negative_control;
use validation::survey::{
    compare, differing, judge, Case, Statistic, Survey, Table, Verdict, CASES, LEAST,
};
#[cfg(feature = "controls")]
use validation::three_arm::swapped_back;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn share(state: u32) -> Statistic {
    Statistic::Share { state, detail: 0 }
}

fn edge_at(column: usize, decays: Vec<u32>) -> Survey {
    let class = |i: usize| Outcome {
        state: if i % 8 < column { 1 } else { 2 },
        detail: 0,
    };
    Survey::new(8, (0..64).map(class).collect(), decays)
}

fn by_hand(column: usize) {
    let a = edge_at(4, vec![1, 2, 3, 4]);
    let near = compare(&a, &edge_at(column, vec![4, 2, 9, 9]));
    let apart = near[&share(1)];
    assert_eq!(apart, 8.0 / 64.0, "the share of class 1 is {apart} apart");
    assert_eq!(near[&share(2)], 8.0 / 64.0);
    assert_eq!(near[&Statistic::Boundary], 0.0);
    assert_eq!(near[&Statistic::ClassBoundary], 0.0);
    // At tick 3, three of a's four have decayed and one of b's.
    assert_eq!(near[&Statistic::Decay], 0.5);
    let none = compare(&a, &edge_at(8, Vec::new()));
    assert_eq!(none[&Statistic::Boundary], 1.0);
    assert_eq!(none[&Statistic::ClassBoundary], 1.0);
    assert_eq!(none[&Statistic::Decay], 1.0);
    let bands = |classes: [u32; 3]| {
        let class = |i: usize| Outcome {
            state: classes[[0, 0, 0, 1, 1, 2, 2, 2][i % 8]],
            detail: 0,
        };
        Survey::new(8, (0..64).map(class).collect(), Vec::new())
    };
    let swapped = compare(&bands([1, 2, 3]), &bands([3, 2, 1]));
    assert_eq!(swapped[&Statistic::Boundary], 0.0);
    // Columns 2 and 5 hold classes 1 and 3, then 3 and 1, three apart; class 2 keeps columns 3 and 4.
    assert_eq!(swapped[&Statistic::ClassBoundary], 0.5);
}

#[test]
fn survey_statistics_by_hand() {
    by_hand(5);
}

negative_control!(
    survey_statistics_by_hand,
    "the edge two columns off",
    expected = "the share of class 1 is 0.25 apart",
    by_hand(6)
);

fn table() -> Table {
    read(&root()).unwrap_or_else(|e| panic!("{e}"))
}

fn check_table(table: &Table) {
    for case in CASES {
        for n in SIZES {
            let row = table
                .row(case, n)
                .unwrap_or_else(|| panic!("no row of {case} at {n}"));
            for l in &row.levels {
                let counted = match l.statistic {
                    Statistic::Share { .. } => (n * n) as f64,
                    Statistic::Boundary | Statistic::ClassBoundary | Statistic::Decay => {
                        l.value.max(LEAST)
                    }
                };
                assert!(
                    l.threshold >= l.noise && l.threshold >= LEAST / counted,
                    "{case} at {n}, {}: a threshold under its noise",
                    l.statistic
                );
            }
        }
    }
}

#[test]
fn survey_table_is_committed() {
    let table = table();
    let text = std::fs::read_to_string(root().join(FILE)).expect("the file");
    assert_eq!(render(&table), text, "the file is not what the code writes");
    check_table(&table);
}

negative_control!(
    survey_table_is_committed,
    "a threshold halved",
    expected = "a threshold under its noise",
    {
        let mut table = table();
        table.rows[0].levels[0].threshold /= 2.0;
        check_table(&table);
    }
);

fn check_current(marched: Case) {
    let table = table();
    let row = table.row(CASES[0], 16).expect("the row");
    let survey = marched.survey(&Cpu, 16, 0).expect("the survey");
    let mut held = 0;
    for l in &row.levels {
        let Statistic::Share { state, detail } = l.statistic else {
            continue;
        };
        let class = Outcome { state, detail };
        let count = survey.classes().iter().filter(|&&c| c == class).count();
        let share = count as f64 / 256.0;
        assert!(
            share == l.value,
            "{}: {share}, calibrated at {}: measure it again (`gate survey-statistic --measure --write`)",
            l.statistic,
            l.value
        );
        held += count;
    }
    assert_eq!(held, 256, "samples in a class the row lacks");
}

#[test]
fn survey_table_is_current() {
    check_current(CASES[0]);
}

negative_control!(
    survey_table_is_current,
    "half the horizon",
    expected = "measure it again",
    check_current(Case {
        t: CASES[0].t / 2.0,
        ..CASES[0]
    })
);

/// `change` of `case`'s survey at 16 × 16, copy `copy`, judged in the GPU's place.
fn check_sees(case: Case, copy: u32, change: impl Fn(&Survey) -> Vec<Outcome>) {
    let table = table();
    let row = table.row(case, 16).expect("the row");
    let cpu = case.survey(&Cpu, 16, 0).expect("the survey");
    let other = case.survey(&Cpu, 16, copy).expect("the other survey");
    let stand_in = Survey::new(16, change(&other), other.decays().to_vec());
    let lines = judge(&stand_in, &cpu, &case.survey_f64(16), row).expect("the lines");
    println!(
        "{case}: {} samples of another class",
        differing(&stand_in, &cpu)
    );
    let red: Vec<String> = lines
        .iter()
        .filter(|l| l.verdict == Verdict::Unexplained)
        .map(|l| l.statistic.to_string())
        .collect();
    assert!(red.is_empty(), "UNEXPLAINED: {red:?}");
}

fn as_is(s: &Survey) -> Vec<Outcome> {
    s.classes().to_vec()
}

#[cfg(feature = "controls")]
fn upside_down(s: &Survey) -> Vec<Outcome> {
    s.classes().chunks(s.n()).rev().flatten().copied().collect()
}

#[cfg(feature = "controls")]
fn ids_swapped(s: &Survey) -> Vec<Outcome> {
    let swapped = s.classes().iter().map(|c| {
        let (state, detail) = swapped_back((c.state, c.detail));
        Outcome { state, detail }
    });
    swapped.collect()
}

#[test]
fn survey_sees_who_is_where() {
    check_sees(CASES[0], 1, as_is);
}

negative_control!(
    survey_sees_who_is_where,
    "the picture upside down",
    expected = "UNEXPLAINED: [\"boundary by class\"]",
    check_sees(CASES[0], 0, upside_down)
);

#[test]
fn survey_sees_who_is_where_stopping_on_escape() {
    check_sees(CASES[1], 1, as_is);
}

negative_control!(
    survey_sees_who_is_where_stopping_on_escape,
    "the picture upside down",
    expected = "UNEXPLAINED: [\"boundary by class\"]",
    check_sees(CASES[1], 0, upside_down)
);

mod ids {
    use super::*;

    #[test]
    fn survey_sees_whose_id_is_whose() {
        check_sees(CASES[0], 2, as_is);
    }

    negative_control!(
        survey_sees_whose_id_is_whose,
        "bodies 0 and 1 swapped in every class",
        expected = "UNEXPLAINED: [\"boundary by class\"]",
        check_sees(CASES[0], 0, ids_swapped)
    );

    #[test]
    fn survey_sees_whose_id_is_whose_stopping_on_escape() {
        check_sees(CASES[1], 2, as_is);
    }

    negative_control!(
        survey_sees_whose_id_is_whose_stopping_on_escape,
        "bodies 0 and 1 swapped in every class",
        expected = "UNEXPLAINED: [\"boundary by class\"]",
        check_sees(CASES[1], 0, ids_swapped)
    );
}

fn check_f64(t: f64) {
    let case = |t| Case { t, ..CASES[0] };
    let narrow = case(4.0).survey(&Cpu, 16, 0).expect("the f32 survey");
    let wide = case(t).survey_f64(16);
    let off = (0..256)
        .filter(|&i| narrow.classes()[i] != wide.classes()[i])
        .count();
    assert!(narrow.decays().len() >= 10, "too few decays to tell");
    assert!(off <= 3, "{off} samples end in another class at f64");
}

#[test]
fn survey_f64_is_the_same_survey() {
    check_f64(4.0);
}

negative_control!(
    survey_f64_is_the_same_survey,
    "the f64 survey stopped at a quarter of the time",
    expected = "samples end in another class at f64",
    check_f64(1.0)
);
