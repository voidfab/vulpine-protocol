//! Float to unsigned conversions with Rust's own `as` semantics, named: a negative or NaN input
//! gives 0 and an input past the range gives the type's maximum. The `cast_sign_loss` lint cannot see that the callers
//! already hold a finite, non-negative value (or want the saturation), so the one cast lives here, with its reason,
//! instead of at every call site. Each function is bit-for-bit the `as` cast it replaces, which `tests` checks on a
//! grid.

macro_rules! float_to {
    ($(#[$meta:meta])* $name:ident, $to:ty) => {
        $(#[$meta])*
        #[expect(
            clippy::cast_sign_loss,
            reason = "a float `as` cast saturates: negative and NaN give 0; this is the one place that says so"
        )]
        pub fn $name(value: f64) -> $to {
            value as $to
        }
    };
}

float_to!(
    /// `value as u64`, saturating.
    to_u64, u64
);
float_to!(
    /// `value as usize`, saturating.
    to_usize, usize
);

#[cfg(test)]
mod tests {
    use super::{to_u64, to_usize};

    #[test]
    fn each_helper_saturates_the_way_an_as_cast_does() {
        let table = [
            (f64::NAN, 0),
            (f64::NEG_INFINITY, 0),
            (-1.5, 0),
            (-0.0, 0),
            (0.4, 0),
            (1.9, 1),
            (4_294_967_295.5, 4_294_967_295),
            (1.0e30, u64::MAX),
            (f64::INFINITY, u64::MAX),
        ];
        for (x, expected) in table {
            assert_eq!(to_u64(x), expected, "{x}");
            assert_eq!(to_usize(x) as u64, expected, "{x}");
        }
    }
}
