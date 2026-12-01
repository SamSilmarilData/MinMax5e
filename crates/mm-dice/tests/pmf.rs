//! Damage distributions on dice small enough to count by hand.

use mm_dice::Pmf;
use mm_testkit::tolerance::assert_close;

fn two_d6() -> Pmf {
    Pmf::die(6).sum_of(2)
}

#[test]
fn a_single_die_is_uniform_over_its_faces() {
    let d8 = Pmf::die(8);
    assert_eq!(d8.support(), (1, 8));
    for face in 1..=8 {
        assert_close(d8.prob(face), 0.125);
    }
    assert_close(d8.mean(), 4.5);
    assert_close(d8.variance(), 63.0 / 12.0);
}

#[test]
fn two_d6_has_the_triangular_distribution() {
    let d = two_d6();
    assert_eq!(d.support(), (2, 12));
    assert_close(d.prob(7), 6.0 / 36.0);
    assert_close(d.prob(2), 1.0 / 36.0);
    assert_close(d.mass(), 1.0);
    assert_close(d.mean(), 7.0);
    assert_close(d.variance(), 35.0 / 6.0);
    assert_close(d.tail(11), 3.0 / 36.0);
    assert_eq!(d.quantile(0.5), 7);
    // 21/36 of the mass is at or below 7, 15/36 at or below 6.
    assert_eq!(d.quantile(15.0 / 36.0 + 0.01), 7);
    assert_eq!(d.quantile(0.0), 2);
    assert_eq!(d.quantile(1.0), 12);
}

#[test]
fn counting_low_faces_as_three_gives_a_d6_mean_of_four() {
    // Research 03 §7.2: "1s and 2s count as 3, so E[d6] = 4".
    let d = Pmf::die(6).at_least(3);
    assert_eq!(d.support(), (3, 6));
    assert_close(d.prob(3), 0.5);
    assert_close(d.mean(), 4.0);
}

#[test]
fn shift_adds_a_flat_modifier() {
    let d = two_d6().shift(7);
    assert_eq!(d.support(), (9, 19));
    assert_close(d.mean(), 14.0);
    assert_close(d.variance(), 35.0 / 6.0);
}

#[test]
fn halving_rounds_each_total_down() {
    // A d6 + 1 resisted: 2, 3 → 1; 4, 5 → 2; 6, 7 → 3.
    let d = Pmf::die(6).shift(1).halved();
    assert_eq!(d.support(), (1, 3));
    for total in 1..=3 {
        assert_close(d.prob(total), 2.0 / 6.0);
    }
    assert_close(d.mean(), 2.0);
    assert_eq!(Pmf::point(7).halved(), Pmf::point(3));
    assert_eq!(Pmf::point(0).halved(), Pmf::point(0));
}

#[test]
fn halving_two_terms_apart_loses_at_most_a_point_to_halving_their_sum() {
    // The premise of `mm_engine::KitParams`' per-term halving. Each total loses a point
    // only when both terms are odd: 3 and 5 halve to 1 + 2 = 3 apart, but 8 halves to 4.
    let (three, five) = (Pmf::point(3), Pmf::point(5));
    let apart = three.halved().mean() + five.halved().mean();
    assert_close(apart, 3.0);
    assert_close(three.convolve(&five).halved().mean(), 4.0);
    // A d6 and a d4: halved apart, a mean of 5/2; summed and then halved, 11/4. A quarter
    // of the pairs are both odd and lose the point: 1/4 less on average.
    let (d6, d4) = (Pmf::die(6), Pmf::die(4));
    assert_close(d6.halved().mean() + d4.halved().mean(), 5.0 / 2.0);
    assert_close(d6.convolve(&d4).halved().mean(), 11.0 / 4.0);
}

#[test]
fn at_most_piles_the_excess_on_the_cap() {
    let d = two_d6().at_most(10);
    assert_eq!(d.support(), (2, 10));
    assert_close(d.prob(10), 6.0 / 36.0);
    assert_close(d.mass(), 1.0);
}

#[test]
fn convolving_independent_dice_adds_them() {
    let d = Pmf::die(4).convolve(&Pmf::die(6));
    assert_eq!(d.support(), (2, 10));
    assert_close(d.prob(5), 4.0 / 24.0);
    assert_close(d.mean(), 6.0);
}

#[test]
fn mix_weights_each_branch() {
    // A quarter of the time 10, otherwise a d4.
    let d = Pmf::mix(&[(0.25, &Pmf::point(10)), (0.75, &Pmf::die(4))]);
    assert_eq!(d.support(), (1, 10));
    assert_close(d.prob(10), 0.25);
    assert_close(d.prob(3), 0.1875);
    assert_close(d.mean(), 0.25 * 10.0 + 0.75 * 2.5);
    assert_close(d.tail(5), 0.25);
}

#[test]
fn branches_of_a_mix_may_be_partial() {
    // Mixing partial distributions with weight 1 adds them: the miss branch (0.4 at 0)
    // and the hit branch (0.6 spread over a d6) together make one attack.
    let miss = Pmf::mix(&[(0.4, &Pmf::point(0))]);
    let hit = Pmf::mix(&[(0.6, &Pmf::die(6))]);
    assert_close(miss.mass(), 0.4);
    let attack = Pmf::mix(&[(1.0, &miss), (1.0, &hit)]);
    assert_close(attack.mass(), 1.0);
    assert_close(attack.mean(), 0.6 * 3.5);
}

#[test]
fn the_mean_of_the_lowest_tenth_takes_part_of_the_bin_that_crosses_it() {
    // 2d6: 2 has 1/36, 3 has 2/36, 4 has 3/36. The lowest 0.1 = 3.6/36 of the mass is
    // all of 2 and 3 and 0.6/36 of the 4s: (2·1 + 3·2 + 4·0.6) / 3.6 = 10.4 / 3.6 = 26/9.
    assert_close(two_d6().mean_of_lowest(0.1), 26.0 / 9.0);
    // All of the mass is the whole mean.
    assert_close(two_d6().mean_of_lowest(1.0), 7.0);
    // A certain total is its own floor.
    assert_close(Pmf::point(8).mean_of_lowest(0.1), 8.0);
}

#[test]
fn the_tail_beyond_the_support_is_positive_zero() {
    // Not −0.0, the empty sum of `Iterator::sum`, which would print as "-0.0".
    assert_eq!(two_d6().tail(13).to_bits(), 0.0_f64.to_bits());
}

#[test]
fn a_negative_modifier_can_take_totals_below_zero() {
    // A d4 hit with a -3 modifier: -2, -1, 0 and 1, each a quarter.
    let hit = Pmf::die(4).shift(-3);
    assert_eq!(hit.support(), (-2, 1));

    // Mixed with a miss before any floor applies, the mix starts below zero.
    let attack = Pmf::mix(&[(0.5, &Pmf::point(0)), (0.5, &hit)]);
    assert_eq!(attack.support(), (-2, 1));
    assert_close(attack.prob(0), 0.5 + 0.125);
    assert_close(attack.mean(), 0.5 * -0.5);

    // Capped at 0, the lowest total stays below zero.
    let capped = hit.at_most(0);
    assert_eq!(capped.support(), (-2, 0));
    assert_close(capped.prob(0), 0.5);

    // Floored at 0: -2, -1 and 0 all count as 0.
    let floored = attack.at_least(0);
    assert_eq!(floored.support(), (0, 1));
    assert_close(floored.prob(0), 0.875);
    assert_close(floored.mean(), 0.125);
}
