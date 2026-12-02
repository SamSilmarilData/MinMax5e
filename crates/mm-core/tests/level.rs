//! A character level, 1 to 20, as a Query file and a flag give it (#144).

use mm_core::Level;

#[test]
fn a_level_is_1_to_20() {
    for level in [1u8, 8, 20] {
        assert_eq!(Level::try_from(level).map(u8::from), Ok(level));
        assert_eq!(level.to_string().parse::<Level>().map(u8::from), Ok(level));
    }
    for level in [0u8, 21, u8::MAX] {
        let error = Level::try_from(level).expect_err("out of range");
        assert_eq!(
            error.to_string(),
            format!("a character level is 1 to 20, not {level}")
        );
    }
    assert!("eight".parse::<Level>().is_err());
    assert!("-1".parse::<Level>().is_err());
}

#[test]
fn a_level_reads_and_writes_as_a_number_and_is_checked_as_it_reads() {
    let level: Level = ron::from_str("8").expect("parses");
    assert_eq!(u8::from(level), 8);
    assert_eq!(ron::to_string(&level).expect("writes"), "8");
    let error = ron::from_str::<Level>("0").expect_err("level 0");
    assert!(
        error
            .to_string()
            .contains("a character level is 1 to 20, not 0"),
        "{error}"
    );
}

#[test]
fn a_level_counts_class_levels_as_a_usize_and_indexes_from_0() {
    let level = Level::try_from(8u8).expect("in range");
    assert_eq!(level.get(), 8usize);
    assert_eq!(level.index(), 7);
    assert_eq!(Level::try_from(20usize).map(Level::get), Ok(20));
    assert!(Level::try_from(300usize).is_err());
}
