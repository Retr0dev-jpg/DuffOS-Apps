//! What stands in for the standard library does what the standard library does.

use pdf_lite::float::Float;
use pdf_lite::sync::{LazyLock, OnceLock};

#[test]
fn numbers() {
    // The next number up or down is close enough: nothing is drawn that finely.
    fn same(ours: f64, theirs: f64) -> bool {
        ours == theirs || (ours.is_nan() && theirs.is_nan()) || (ours - theirs).abs() <= theirs.abs() * 1e-6
    }
    let numbers = [
        0.0, -0.0, 0.5, -0.5, 1.0, 1.5, -1.5, 2.5, -2.5, 3.7, -3.7, 255.4999, 1e-20, 1e9, -1e9, f32::MAX,
        f32::MIN_POSITIVE, f32::INFINITY, f32::NEG_INFINITY, f32::NAN,
    ];
    for x in numbers {
        let wide = f64::from(x);
        macro_rules! check {
            ($($name:ident)*) => { $(
                assert!(same(Float::$name(x).into(), x.$name().into()), "{} of {x}", stringify!($name));
                assert!(same(Float::$name(wide), wide.$name()), "{} of {wide}", stringify!($name));
            )* };
        }
        check!(sqrt ln log2 log10 sin cos floor ceil round trunc);
        for y in numbers {
            assert!(same(Float::powf(x, y).into(), x.powf(y).into()), "{x} to the power of {y}");
            assert!(same(Float::atan2(x, y).into(), x.atan2(y).into()), "the angle of {x} and {y}");
        }
        for y in -3..=3 {
            assert!(same(Float::powi(x, y).into(), x.powi(y).into()), "{x} to the power of {y}");
        }
    }
}

#[test]
fn worked_out_once() {
    static TABLE: LazyLock<Vec<u32>> = LazyLock::new(|| (0..100).collect());
    assert_eq!(TABLE[42], 42);
    assert!(core::ptr::eq(&*TABLE, &*TABLE));

    let once = OnceLock::new();
    assert_eq!(*once.get_or_init(|| 1), 1);
    assert_eq!(*once.get_or_init(|| panic!("a second time")), 1);
}
