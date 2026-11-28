//! The in-tree `SplitMix64` generator matches Vigna's reference (`splitmix64.c`, public
//! domain), as published test vectors give it.

use mm_testkit::monte_carlo::SplitMix64;

fn first_five(seed: u64) -> [u64; 5] {
    let mut rng = SplitMix64::new(seed);
    std::array::from_fn(|_| rng.next_u64())
}

#[test]
fn seed_0_gives_the_reference_sequence() {
    assert_eq!(
        first_five(0),
        [
            0xE220_A839_7B1D_CDAF,
            7_960_286_522_194_355_700,
            487_617_019_471_545_679,
            17_909_611_376_780_542_444,
            1_961_750_202_426_094_747,
        ]
    );
}

#[test]
fn seed_1234567_gives_the_reference_sequence() {
    assert_eq!(
        first_five(1_234_567),
        [
            6_457_827_717_110_365_317,
            3_203_168_211_198_807_973,
            9_817_491_932_198_370_423,
            4_593_380_528_125_082_431,
            16_408_922_859_458_223_821,
        ]
    );
}

#[test]
fn a_d20_is_never_off_the_die() {
    let mut rng = SplitMix64::new(7);
    let mut seen = [false; 20];
    for _ in 0..10_000 {
        let face = rng.below(20);
        seen[usize::try_from(face).expect("a face fits a usize")] = true;
    }
    assert!(
        seen.iter().all(|&s| s),
        "every face of 0..20 comes up in 10,000 rolls"
    );
}
