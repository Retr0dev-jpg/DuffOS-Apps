//! `math.h`: the functions of the crate `libm` of the Rust project under the names of C, and `errno` for what
//! cannot be calculated.
//!
//! Every function is there for `double`, for `float` (with an `f` behind its name) and for `long double`, which is a
//! `double` here (with an `l`).

use core::ffi::{c_char, c_int};

use duffos_sdk::float::math as libm;

use crate::error::{self, EDOM, ERANGE};

/// The two kinds of floating-point numbers, as far as the errors want to know them.
trait Number: Copy {
    fn is_finite(self) -> bool;
    fn is_nan(self) -> bool;
}

impl Number for f32 {
    fn is_finite(self) -> bool {
        self.is_finite()
    }
    fn is_nan(self) -> bool {
        self.is_nan()
    }
}

impl Number for f64 {
    fn is_finite(self) -> bool {
        self.is_finite()
    }
    fn is_nan(self) -> bool {
        self.is_nan()
    }
}

/// Says in `errno` if what came out is no number although one went in, or is too large although nothing infinite
/// went in. All functions of C have this in common.
fn told<T: Number>(result: T, from: &[T]) -> T {
    if !result.is_finite() {
        if result.is_nan() {
            if !from.iter().any(|number| number.is_nan()) {
                error::set(EDOM);
            }
        } else if from.iter().all(|number| number.is_finite()) {
            error::set(ERANGE);
        }
    }
    result
}

/// Functions of numbers: the name for `double`, for `float` and for `long double`, and how many numbers they take.
macro_rules! functions {
    ($($double:ident $float:ident $long:ident = $of:ident $of_float:ident ($($argument:ident),*);)*) => {$(
        exported! {
            fn $double($($argument: f64),*) -> f64 {
                told(libm::$of($($argument),*), &[$($argument),*])
            }
            fn $float($($argument: f32),*) -> f32 {
                told(libm::$of_float($($argument),*), &[$($argument),*])
            }
            fn $long($($argument: f64),*) -> f64 {
                told(libm::$of($($argument),*), &[$($argument),*])
            }
        }
    )*};
}

functions! {
    acos acosf acosl = acos acosf (x);
    asin asinf asinl = asin asinf (x);
    atan atanf atanl = atan atanf (x);
    cos cosf cosl = cos cosf (x);
    sin sinf sinl = sin sinf (x);
    tan tanf tanl = tan tanf (x);
    acosh acoshf acoshl = acosh acoshf (x);
    asinh asinhf asinhl = asinh asinhf (x);
    atanh atanhf atanhl = atanh atanhf (x);
    cosh coshf coshl = cosh coshf (x);
    sinh sinhf sinhl = sinh sinhf (x);
    tanh tanhf tanhl = tanh tanhf (x);
    exp expf expl = exp expf (x);
    exp2 exp2f exp2l = exp2 exp2f (x);
    expm1 expm1f expm1l = expm1 expm1f (x);
    log logf logl = log logf (x);
    log10 log10f log10l = log10 log10f (x);
    log1p log1pf log1pl = log1p log1pf (x);
    log2 log2f log2l = log2 log2f (x);
    cbrt cbrtf cbrtl = cbrt cbrtf (x);
    fabs fabsf fabsl = fabs fabsf (x);
    sqrt sqrtf sqrtl = sqrt sqrtf (x);
    erf erff erfl = erf erff (x);
    erfc erfcf erfcl = erfc erfcf (x);
    lgamma lgammaf lgammal = lgamma lgammaf (x);
    tgamma tgammaf tgammal = tgamma tgammaf (x);
    ceil ceilf ceill = ceil ceilf (x);
    floor floorf floorl = floor floorf (x);
    nearbyint nearbyintf nearbyintl = rint rintf (x);
    rint rintf rintl = rint rintf (x);
    round roundf roundl = round roundf (x);
    trunc truncf truncl = trunc truncf (x);
    atan2 atan2f atan2l = atan2 atan2f (x, y);
    copysign copysignf copysignl = copysign copysignf (x, y);
    fdim fdimf fdiml = fdim fdimf (x, y);
    fmax fmaxf fmaxl = fmax fmaxf (x, y);
    fmin fminf fminl = fmin fminf (x, y);
    fmod fmodf fmodl = fmod fmodf (x, y);
    hypot hypotf hypotl = hypot hypotf (x, y);
    nextafter nextafterf nextafterl = nextafter nextafterf (x, y);
    pow powf powl = pow powf (x, y);
    remainder remainderf remainderl = remainder remainderf (x, y);
    fma fmaf fmal = fma fmaf (x, y, z);
}

/// The other functions of a number, which take or answer something else as well. `$kind` is the type of the number, and the
/// names in the brackets are those of `libm`.
macro_rules! others {
    ($kind:ty: $($name:ident)*; [$of_frexp:ident $of_scalbn:ident $of_modf:ident $of_remquo:ident $of_ilogb:ident $of_rint:ident $of_round:ident]) => {
        others! { @named $kind: $($name)*; $of_frexp $of_scalbn $of_modf $of_remquo $of_ilogb $of_rint $of_round }
    };
    (@named $kind:ty:
        $frexp:ident $ldexp:ident $scalbn:ident $scalbln:ident $modf:ident $remquo:ident $nan:ident $ilogb:ident $logb:ident
        $lrint:ident $lround:ident $llrint:ident $llround:ident;
        $of_frexp:ident $of_scalbn:ident $of_modf:ident $of_remquo:ident $of_ilogb:ident $of_rint:ident $of_round:ident) => {
        exported! {
            /// A number from a half up to one, and by which power of two it was multiplied.
            fn $frexp(x: $kind, exponent: *mut c_int) -> $kind {
                let (part, power) = if x == 0.0 || !x.is_finite() { (x, 0) } else { libm::$of_frexp(x) };
                // SAFETY: the caller has a number there.
                unsafe { exponent.write(power) };
                part
            }

            fn $ldexp(x: $kind, exponent: c_int) -> $kind {
                told(libm::$of_scalbn(x, exponent), &[x])
            }

            fn $scalbn(x: $kind, exponent: c_int) -> $kind {
                told(libm::$of_scalbn(x, exponent), &[x])
            }

            fn $scalbln(x: $kind, exponent: i64) -> $kind {
                // No number is so large or so small that more than this would make a difference.
                told(libm::$of_scalbn(x, exponent.clamp(-10_000, 10_000) as c_int), &[x])
            }

            /// What is behind the point. What is in front of it goes to `whole`.
            fn $modf(x: $kind, whole: *mut $kind) -> $kind {
                let (behind, in_front) = if x.is_infinite() { ((0.0 as $kind).copysign(x), x) } else { libm::$of_modf(x) };
                // SAFETY: the caller has a number there.
                unsafe { whole.write(in_front) };
                behind
            }

            fn $remquo(x: $kind, y: $kind, quotient: *mut c_int) -> $kind {
                let (rest, bits) = libm::$of_remquo(x, y);
                // SAFETY: the caller has a number there.
                unsafe { quotient.write(bits) };
                told(rest, &[x, y])
            }

            /// No number. What the text says would be bits that nobody looks at.
            fn $nan(_text: *const c_char) -> $kind {
                <$kind>::NAN
            }

            fn $ilogb(x: $kind) -> c_int {
                if x == 0.0 || !x.is_finite() {
                    error::set(EDOM);
                }
                libm::$of_ilogb(x)
            }

            fn $logb(x: $kind) -> $kind {
                match () {
                    () if x == 0.0 => told(<$kind>::NEG_INFINITY, &[x]),
                    () if x.is_infinite() => <$kind>::INFINITY,
                    () if x.is_nan() => x,
                    () => libm::$of_ilogb(x) as $kind,
                }
            }

            fn $lrint(x: $kind) -> i64 {
                whole(libm::$of_rint(x).into())
            }

            fn $lround(x: $kind) -> i64 {
                whole(libm::$of_round(x).into())
            }

            fn $llrint(x: $kind) -> i64 {
                whole(libm::$of_rint(x).into())
            }

            fn $llround(x: $kind) -> i64 {
                whole(libm::$of_round(x).into())
            }
        }
    };
}

/// A number without anything behind the point as a whole one, or the smallest one there is if it has no room there: that
/// is what the instruction for this answers.
fn whole(x: f64) -> i64 {
    const TOO_LARGE: f64 = 9_223_372_036_854_775_808.0;
    if (-TOO_LARGE..TOO_LARGE).contains(&x) {
        x as i64
    } else {
        error::set(EDOM);
        i64::MIN
    }
}

others! { f64: frexp ldexp scalbn scalbln modf remquo nan ilogb logb lrint lround llrint llround;
    [frexp scalbn modf remquo ilogb rint round] }
others! { f32: frexpf ldexpf scalbnf scalblnf modff remquof nanf ilogbf logbf lrintf lroundf llrintf llroundf;
    [frexpf scalbnf modff remquof ilogbf rintf roundf] }
others! { f64: frexpl ldexpl scalbnl scalblnl modfl remquol nanl ilogbl logbl lrintl lroundl llrintl llroundl;
    [frexp scalbn modf remquo ilogb rint round] }

exported! {
    fn nexttoward(x: f64, y: f64) -> f64 {
        told(libm::nextafter(x, y), &[x, y])
    }

    fn nexttowardl(x: f64, y: f64) -> f64 {
        told(libm::nextafter(x, y), &[x, y])
    }

    /// The next `float` on the way to a number that is finer than a `float`.
    fn nexttowardf(x: f32, y: f64) -> f32 {
        let wide = f64::from(x);
        match () {
            () if wide == y => y as f32,
            () if wide.is_nan() || y.is_nan() => f32::NAN,
            () => told(libm::nextafterf(x, if y > wide { f32::INFINITY } else { f32::NEG_INFINITY }), &[x]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A result, and what is in `errno` after it.
    fn asked<T>(f: impl FnOnce() -> T) -> (T, c_int) {
        error::set(0);
        (f(), error::get())
    }

    // SAFETY, for all of them: the functions take numbers, and places for some that are there.

    #[test]
    fn what_cannot_be_calculated_says_so() {
        unsafe {
            assert_eq!(asked(|| sqrt(2.25)), (1.5, 0));
            let (root, number) = asked(|| sqrt(-1.0));
            assert!(root.is_nan() && number == EDOM);
            let (root, number) = asked(|| sqrtf(f32::NAN));
            assert!(root.is_nan() && number == 0);
            assert_eq!(asked(|| log(0.0)), (f64::NEG_INFINITY, ERANGE));
            assert_eq!(asked(|| exp(1000.0)), (f64::INFINITY, ERANGE));
            assert_eq!(asked(|| exp(f64::INFINITY)), (f64::INFINITY, 0));
            assert_eq!(asked(|| powf(10.0, 39.0)), (f32::INFINITY, ERANGE));
            assert_eq!(asked(|| ldexp(1.0, 2000)), (f64::INFINITY, ERANGE));
            assert_eq!(asked(|| ilogb(0.0)), (libm::ilogb(0.0), EDOM));
        }
    }

    #[test]
    fn numbers_are_taken_apart_and_put_together() {
        let (mut power, mut whole) = (7, 7.0);
        unsafe {
            assert_eq!((frexp(-10.0, &raw mut power), power), (-0.625, 4));
            assert_eq!((frexp(f64::INFINITY, &raw mut power), power), (f64::INFINITY, 0));
            assert_eq!((frexp(5e-324, &raw mut power), power), (0.5, -1073));
            assert_eq!((ldexp(0.625, 4), scalbnf(1.5, -1), scalbln(1.0, i64::MIN)), (10.0, 0.75, 0.0));
            assert_eq!((modf(-2.75, &raw mut whole), whole), (-0.75, -2.0));
            assert_eq!((modf(f64::NEG_INFINITY, &raw mut whole).to_bits(), whole), ((-0.0f64).to_bits(), f64::NEG_INFINITY));
            assert_eq!((remquo(7.0, 2.0, &raw mut power), power & 7), (-1.0, 4));
            assert_eq!((logb(10.0), logb(0.25), logb(f64::INFINITY)), (3.0, -2.0, f64::INFINITY));
        }
    }

    #[test]
    fn numbers_become_whole_ones() {
        unsafe {
            assert_eq!((lround(2.5), lrint(2.5), llroundf(-2.5), lrintf(-3.5)), (3, 2, -3, -4));
            assert_eq!((nearbyint(0.5), rint(1.5), round(0.5), trunc(-1.9), floorl(-1.1), ceilf(1.1)), (0.0, 2.0, 1.0, -1.0, -2.0, 2.0));
            assert_eq!(asked(|| lround(1e19)), (i64::MIN, EDOM));
            assert_eq!(asked(|| lrint(-9_223_372_036_854_775_808.0)), (i64::MIN, 0));
        }
    }

    #[test]
    fn the_next_number_is_the_next_one() {
        unsafe {
            assert_eq!(nextafter(1.0, 2.0), 1.0 + f64::EPSILON);
            assert_eq!((nexttowardf(1.0, 1.000_000_000_1), nexttowardf(1.0, 1.0)), (1.0 + f32::EPSILON, 1.0));
            assert_eq!(nexttowardf(1.0, -1e300), 1.0 - f32::EPSILON / 2.0);
            assert!(nan(c"".as_ptr()).is_nan() && nexttowardf(1.0, f64::NAN).is_nan());
        }
    }
}
