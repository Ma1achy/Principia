//! The `linear-decode` and `det-jd-links` gates: the runner on their fixtures, what each judges a fault, and the seam,
//! upload and morph measurements at a size a test can afford. Each pass criterion is written above its test, before its run.

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use engine::blend_cover::Bit;
use engine::deep::{delta, morph, Refusal};
use engine::first_slice::narrow;
use engine::path::blend::{Blend, LatentLeaves, Leaves, Pixel};
use engine::path::{anchor, BlendPath, PathError, View};
use engine::quadtree::pow2;
use kernel::decode::degenerate::Degenerate;
use kernel::decode::Decoded;
use kernel::generated::links::Defaults;
use kernel::stage::decode::{ic_words, write_ic};
use validation::decoder_test11::{self, faults, fitted, morphs, seams, Fit, LinearDecodeGate};
use validation::det_jd_links::{self, areas, selections, Arm, DetJdLinksGate, Sum, ARMS};
use validation::gate::{self, Gate, Verdict};
use validation::negative_control;
use validation::patch_admission::{self, PatchAdmissionGate};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `input`'s verdict from the gate.
fn verdict(gate: &dyn Gate, input: &str) -> Verdict {
    let config = gate::config(&root(), gate.name()).expect("the gate's config");
    let path = root().join("fixtures/gates").join(gate.name()).join(input);
    let mut value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the input")).expect("JSON");
    value.as_object_mut().expect("an object").remove("expected");
    gate.run(&config, input, &value).expect("a report").verdict
}

// Pass criterion: the affine, exponential-map and (L_z, E) charts pass at the gate's tolerance. Control: slopes a
// thousandth too long.
fn check_linear(input: &str) {
    assert_eq!(
        verdict(&LinearDecodeGate, input),
        Verdict::Pass,
        "{input} did not pass linear-decode"
    );
}

#[test]
fn linear_decode_passes_its_charts() {
    check_linear("charts.json");
}

negative_control!(
    linear_decode_passes_its_charts,
    "slopes a thousandth too long must fail",
    expected = "did not pass linear-decode",
    check_linear("stretched.json")
);

// Pass criterion: a fit of slope 2.01 with the centre and the records right has no fault at tolerance 0.02; one off the
// slope, off the centre, with equal neighbours, or with no slope has exactly one. Control: a judge that reads no
// centre.
fn check_faults(judge: fn(&Fit, f64) -> Vec<String>) {
    let good = Fit {
        errors: vec![],
        slope: 2.01,
        curvature: 1.0,
        size: 1.0,
        centred: true,
        distinct: [20, 20],
        collapsed: false,
    };
    assert_eq!(judge(&good, 0.02), Vec::<String>::new());
    let with = |f: fn(&mut Fit)| {
        let mut g = good.clone();
        f(&mut g);
        g
    };
    for (what, bad) in [
        ("slope", with(|f| f.slope = 1.97)),
        ("no slope", with(|f| f.slope = f64::NAN)),
        ("centre", with(|f| f.centred = false)),
        ("records", with(|f| f.collapsed = true)),
    ] {
        assert_eq!(
            judge(&bad, 0.02).len(),
            1,
            "a fault of the {what} is missed"
        );
    }
}

#[test]
fn linear_decode_names_each_fault() {
    check_faults(faults);
}

negative_control!(
    linear_decode_names_each_fault,
    "a judge blind to the centre must fail",
    expected = "a fault of the centre is missed",
    check_faults(|f, t| {
        let mut f = f.clone();
        f.centred = true;
        faults(&f, t)
    })
);

// Pass criterion: the fit of `3·h^k` over eight levels is `k` to 1e-12, for `k` = 1, 2, 3. Control: a mis-set exponent.
fn check_fitted(off: f64) {
    for k in [1.0, 2.0, 3.0] {
        let errors: Vec<(i32, f64)> = (10..18)
            .map(|l| (l, 3.0 * 2f64.powf(-f64::from(l + 1) * (k + off))))
            .collect();
        let got = fitted(&errors);
        assert!((got - k).abs() <= 1e-12, "the fit of h^{k} is {got}");
    }
}

#[test]
fn linear_decode_fit_is_least_squares() {
    check_fitted(0.0);
}

negative_control!(
    linear_decode_fit_is_least_squares,
    "errors of another power must fail",
    expected = "the fit of h^",
    check_fitted(0.1)
);

// Pass criterion: a patched quad's upload is 128 bytes a sample, 15 floats, a tag and the 64-byte descriptor.
// Control: the 136 bytes a sample would be with two more words.
fn check_upload(bytes: usize) {
    for n in [1, 16] {
        assert_eq!(
            decoder_test11::uploaded(n).expect("a patch"),
            n * n * bytes,
            "a patched quad of {n} × {n} does not upload {bytes} bytes a sample"
        );
    }
}

#[test]
fn linear_decode_upload_is_the_records() {
    check_upload(128);
}

negative_control!(
    linear_decode_upload_is_the_records,
    "another record size must fail",
    expected = "does not upload",
    check_upload(136)
);

// Pass criterion: over 60 edges at level 21 of each chart, decode only, the tally misses none of the measurement's
// criteria (`seams`' note). Control: the seam taken with the neighbour's centre two ulps off.
fn check_seams(moved: bool) {
    for (name, sim) in seams::charts() {
        let mut t = seams::tally(&sim, 21, 60, false).expect("a tally");
        assert_eq!(t.edges, 60);
        if moved {
            t.patched[1] = t.moved;
        }
        let misses = t.misses();
        assert!(misses.is_empty(), "{name}: {}", misses.join("; "));
    }
}

#[test]
fn patched_quads_meet_at_their_seams() {
    check_seams(false);
}

negative_control!(
    patched_quads_meet_at_their_seams,
    "a neighbour two ulps off must show as a seam",
    expected = "the seam step is not the exact records'",
    check_seams(true)
);

// Pass criterion: every selection of links passes at the gate's tolerance. Control: the log-dets at the default
// parameters.
fn check_det(input: &str) {
    assert_eq!(
        verdict(&DetJdLinksGate, input),
        Verdict::Pass,
        "{input} did not pass {}",
        det_jd_links::NAME
    );
}

#[test]
fn det_jd_links_passes_every_selection() {
    check_det("links.json");
}

negative_control!(
    det_jd_links_passes_every_selection,
    "log-dets at the wrong parameters must fail",
    expected = "did not pass det-jd-links",
    check_det("default_parameters.json")
);

// Pass criterion: the selections are the 18 products of the blocks' links, and in each every arm's two areas agree to
// 1e-11 at a point off zero. Control: each area read against another arm's.
fn check_arms(against: fn(usize) -> Arm) {
    let all = selections(1.0);
    assert_eq!(all.len(), 18);
    let z = [0.7, -0.4, 0.9, 0.2, -1.1, 0.3, 0.5, -0.8];
    for links in &all {
        for (k, arm) in ARMS.into_iter().enumerate() {
            let [got, _] = areas(arm, z, links, Sum::Registry).expect("a patch");
            let [_, want] = areas(against(k), z, links, Sum::Registry).expect("a patch");
            assert!(
                (got - want).abs() <= 1e-11 * want,
                "{arm:?}: the area is {got}, the links give {want}"
            );
        }
    }
}

#[test]
fn det_jd_links_arms_hold_link_by_link() {
    check_arms(|k| ARMS[k]);
}

negative_control!(
    det_jd_links_arms_hold_link_by_link,
    "another arm's links must fail",
    expected = "the links give",
    check_arms(|k| ARMS[(k + 1) % 4])
);

// Pass criterion: every sample of a morph's patched quads at levels 14 and 21 is within 1/32 of a step of its own
// decode and every shared edge within 1/16, slopes a hundredth too long are refused on each, and at 21 all 12 random
// quads of each morph are patched. Control: a tally that reads the long slopes' miss as the patch's.
fn check_morphs(long: bool) {
    let ends = morphs::ends();
    for (name, blend) in morphs::blends() {
        for level in [14, 21] {
            let mut t = morphs::tally(&blend, &ends, level, 12).expect("a tally");
            // At 14 a quad near a collision may still bend too much, and is then decoded exactly.
            let least = if level == 21 { 12 } else { 1 };
            assert!(
                t.patched >= least,
                "{name} at {level}: {} patched",
                t.patched
            );
            if long {
                t.miss[0] = t.wrong;
            }
            let misses = t.misses();
            assert!(
                misses.is_empty(),
                "{name} at {level}: {}",
                misses.join("; ")
            );
        }
    }
}

#[test]
fn a_morphs_patch_holds_at_every_sample() {
    check_morphs(false);
}

negative_control!(
    a_morphs_patch_holds_at_every_sample,
    "slopes a hundredth too long must fail",
    expected = "of a step off",
    check_morphs(true)
);

// Pass criterion: no patch, for the reason named, where the quad is too coarse, holds a collision of the inner pair or
// the point where the ends' shapes are opposite, holds the pin of a locked morph, or has a corner with no system; and
// the cover of each is every sample's own decode, bit for bit, with its mask. Control: the patch's records taken there.
fn check_refused(patched: bool) {
    let ends = morphs::ends();
    let one = NonZeroUsize::MIN;
    let blends = morphs::blends();
    let of = |k: usize| blends[k].1.clone();
    let (level, middle) = (14, [0.5 + 1e-5; 2]);
    let locked = {
        let mut a = of(0).a.clone();
        a.sim.lock.locked = true;
        a.sim.lock.z_locked = a.sim.plane.z0;
        let a = anchor::record(&a, &ends).expect("a pin with a state");
        Blend::new(a, of(0).b.clone(), BlendPath::BlockLine, 0.37).expect("a share")
    };
    assert!(locked.lock().is_some());
    let bent = |r: &Refusal| matches!(r, Refusal::Bent(_));
    type Case = (&'static str, Blend, i32, [f64; 2], fn(&Refusal) -> bool);
    let cases: [Case; 4] = [
        ("coarse", of(0), 2, [0.3; 2], bent),
        ("collision", of(4), level, middle, bent),
        ("opposite", of(3), level, middle, |r| {
            matches!(r, Refusal::Flags)
        }),
        ("pin", locked, level, middle, |r| matches!(r, Refusal::Pin)),
    ];
    for (what, blend, level, at, why) in cases {
        let half = [pow2(-(level + 1)); 2];
        let centre = at.map(|x| ((x / (2.0 * half[0])).floor() * 2.0 + 1.0) * half[0]);
        let (cover, refusal) = morph::cover(&blend, &ends, centre, half, [16; 2], one).unwrap();
        assert!(refusal.as_ref().is_some_and(why), "{what}: {refusal:?}");
        let words = if patched {
            // The centre's start at every sample, what a patch of no slope would write.
            cover.words[..ic_words()].repeat(256)
        } else {
            cover.words
        };
        for i in 0..256 {
            let d = delta(half, [16; 2], i);
            let own = blend.decode(&ends, [centre[0] + d[0], centre[1] + d[1]]);
            let Ok(Pixel::State { decoded, .. }) = own else {
                panic!("{what}: no system at {i}");
            };
            let mut want = vec![0; ic_words()];
            write_ic(&mut want, 0, &narrow(&decoded.ic));
            assert_eq!(
                words[i * ic_words()..(i + 1) * ic_words()],
                want,
                "{what}: sample {i} is not its own decode"
            );
        }
    }
    // An end with no system left of ¼: a quad across the line is blank there and nowhere else.
    let half = [pow2(-5); 2];
    let (cover, refusal) =
        morph::cover(&of(0), &LeftTiny, [0.25, 0.5], half, [16; 2], one).unwrap();
    assert!(matches!(refusal, Some(Refusal::Blank(_))), "{refusal:?}");
    for (i, mask) in cover.mask.iter().enumerate() {
        assert_eq!(Bit::Blank.is_in(*mask), i % 16 < 8, "the mask at {i}");
    }
}

/// The latent leaves with end A tagged as no system left of ¼.
struct LeftTiny;

impl Leaves for LeftTiny {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = LatentLeaves::<Defaults>::new().decode(view, p)?;
        if view.sim.plane.z0 == morphs::A.z0 && p[0] < 0.25 {
            d.degenerate = Some(Degenerate::M01Tiny);
        }
        Ok(d)
    }
}

#[test]
fn a_morph_with_no_patch_is_its_own_decode() {
    check_refused(false);
}

negative_control!(
    a_morph_with_no_patch_is_its_own_decode,
    "one start for the whole quad must fail",
    expected = "is not its own decode",
    check_refused(true)
);

// Pass criterion: a NaN anywhere among the components makes the gap a NaN; a patch with a NaN slope misses by a NaN and
// its seam with a sound neighbour is one. Control: a finite number in the NaN's place.
fn check_reductions(x: f64) {
    for k in [0, 7, 14] {
        let mut a = [1.0; 15];
        a[k] += x;
        let gap = decoder_test11::gap(&a, &[0.0; 15]);
        assert!(gap.is_nan(), "a gap drops the NaN: {gap}");
    }
    let (half, centre, ends) = ([pow2(-15); 2], [0.3; 2], morphs::ends());
    let blend = morphs::blends()[0].1.clone();
    let good = morph::linearise_morph(&blend, &ends, centre, half, [16; 2]).expect("a patch");
    let mut bad = good;
    bad.slopes[0][9] += x;
    let [off, _] = morphs::miss(&blend, &ends, centre, &bad).expect("decodes");
    assert!(off.is_nan(), "the miss drops a NaN");
    for pair in [[&good, &bad], [&bad, &good]] {
        assert!(
            morphs::seam(pair[0], pair[1]).is_nan(),
            "a seam drops a NaN"
        );
    }
}

#[test]
fn a_nan_reaches_every_measured_distance() {
    check_reductions(f64::NAN);
}

negative_control!(
    a_nan_reaches_every_measured_distance,
    "a finite number in the NaN's place must fail",
    expected = "a gap drops the NaN",
    check_reductions(0.0)
);

// Pass criterion: a morph's tally with a NaN miss, seam or least wrong miss misses exactly one criterion, and one with
// none misses none. Control: a number within every bound in the NaN's place.
fn check_morph_tally(x: f64) {
    let good = morphs::Tally {
        patched: 1,
        wrong: 1.0,
        ..Default::default()
    };
    assert!(good.misses().is_empty());
    type Set = fn(&mut morphs::Tally, f64);
    let sets: [Set; 3] = [|t, x| t.miss[0] = x, |t, x| t.seam = x, |t, x| t.wrong = x];
    for set in sets {
        let mut t = good.clone();
        set(&mut t, x);
        assert_eq!(t.misses().len(), 1, "a morph's tally reads it as within");
    }
}

#[test]
fn a_morphs_tally_counts_a_nan_as_a_miss() {
    check_morph_tally(f64::NAN);
}

negative_control!(
    a_morphs_tally_counts_a_nan_as_a_miss,
    "a number within the bounds must fail",
    expected = "a morph's tally reads it as within",
    check_morph_tally(0.0)
);

// Pass criterion: a seam tally with a NaN in it misses a criterion, and one with none misses none; and the furthest
// record of two tallies is a NaN whichever has it. Control: numbers within every bound.
fn check_seam_tally(x: f64) {
    let good = seams::Tally {
        records: 300,
        exact: [1.0; 2],
        patched: [1.0; 2],
        moved: 2.0,
        ..Default::default()
    };
    assert!(good.misses().is_empty());
    type Set = fn(&mut seams::Tally, f64);
    let sets: [Set; 3] = [
        |t, x| t.furthest = x,
        |t, x| t.patched[0] = x,
        |t, x| t.moved = 2.0 * x,
    ];
    for set in sets {
        let mut t = good;
        set(&mut t, x);
        assert!(!t.misses().is_empty(), "a seam tally reads it as within");
    }
    let mut bad = good;
    bad.furthest = x;
    for sum in [good.with(&bad), bad.with(&good)] {
        assert!(sum.furthest.is_nan(), "a sum of tallies drops a NaN");
    }
}

#[test]
fn a_seam_tally_counts_a_nan_as_a_miss() {
    check_seam_tally(f64::NAN);
}

negative_control!(
    a_seam_tally_counts_a_nan_as_a_miss,
    "a number within the bounds must fail",
    expected = "a seam tally reads it as within",
    check_seam_tally(1.0)
);

// Pass criterion: a fit whose footprint meets a kink of its chart is refused with the kink named. Control: the charts
// that have none there.
fn check_kink(input: &str) {
    let gate = LinearDecodeGate;
    let config = gate::config(&root(), gate.name()).expect("the gate's config");
    let path = root().join("fixtures/gates/linear-decode").join(input);
    let mut value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the input")).expect("JSON");
    value.as_object_mut().expect("an object").remove("expected");
    let got = gate.run(&config, input, &value).map(|r| r.verdict);
    assert!(
        got.as_ref().is_err_and(|e| e.contains("Kink")),
        "{input} is not refused at its kink: {got:?}"
    );
}

#[test]
fn linear_decode_refuses_a_kink() {
    check_kink("kink.json");
}

negative_control!(
    linear_decode_refuses_a_kink,
    "a smooth centre must fail",
    expected = "is not refused at its kink",
    check_kink("charts.json")
);

// ---- Which samples a deep quad's patch places. ---------------------------------------------------------------------

// Pass criterion: on 20 quads of each set, two a level (the gate itself takes 512), on, beside and away from the edge of
// the systems and the sphere's centre, and on the Burrau charts, no start a patch places differs from its decode's in a
// bit, no number is past its bound, and away from the edges at most 1 sample in 20 is decoded. Control: the slopes with no bound on what they miss.
fn check_admission(route: patch_admission::Route) {
    use patch_admission::Set;
    for set in [
        Set::EdgeInside,
        Set::EdgeNear,
        Set::LzEnergyAway,
        Set::KinkNear,
        Set::ShapeSphereAway,
        Set::Burrau,
    ] {
        let tally = patch_admission::judged(set, 20, route).expect("a tally");
        println!("{set:?}: {tally:?}");
        assert_eq!(
            patch_admission::faults(set, &tally, 0.05),
            Vec::<String>::new(),
            "a patch's starts are out of bounds on {set:?}"
        );
    }
}

#[test]
fn patch_admission_passes_its_charts() {
    check_admission(patch_admission::Route::Shipped);
}

negative_control!(
    patch_admission_passes_its_charts,
    "slopes with no bound must fail",
    expected = "a patch's starts are out of bounds",
    check_admission(patch_admission::Route::Unbounded)
);

// Pass criterion: on 40 latent quads whose slice centre is 30 to 150,000 out along `z_β`, every one with a patch, no start
// placed differs from its decode's in a bit and no number is past its bound; and some samples are placed. Control: the
// bound without the size of the centre, at which the decode rounds.
fn check_far_centre(route: patch_admission::Route) {
    let set = patch_admission::Set::FarCentre;
    let tally = patch_admission::judged(set, 40, route).expect("a tally");
    assert_eq!(tally.with_patch, 40);
    assert!(tally.placed > 0, "nothing is placed");
    assert_eq!(
        patch_admission::faults(set, &tally, 0.05),
        Vec::<String>::new(),
        "a far centre's rounding is out of bounds"
    );
}

#[test]
fn a_far_slice_centre_is_within_the_bound() {
    check_far_centre(patch_admission::Route::Shipped);
}

negative_control!(
    a_far_slice_centre_is_within_the_bound,
    "a bound blind to the centre must fail",
    expected = "a far centre's rounding is out of bounds",
    check_far_centre(patch_admission::Route::CentreLeftOut)
);

// Pass criterion: a check that lets no patch through fails the gate, which counts what is decoded, on the fixture too.
// Control: the shipped one.
fn check_refusing(route: patch_admission::Route) {
    let set = patch_admission::Set::LzEnergyAway;
    let tally = patch_admission::judged(set, 4, route).expect("a tally");
    assert_eq!(tally.wrong, 0);
    assert_eq!(
        patch_admission::faults(set, &tally, 0.05).len(),
        1,
        "decoding everything is not a fault"
    );
    assert_eq!(
        verdict(&PatchAdmissionGate, "refuses_all.json"),
        Verdict::Fail
    );
}

#[test]
fn a_check_that_patches_nothing_fails() {
    check_refusing(patch_admission::Route::RefusesAll);
}

negative_control!(
    a_check_that_patches_nothing_fails,
    "a check that patches them must have no fault",
    expected = "decoding everything is not a fault",
    check_refusing(patch_admission::Route::Shipped)
);
