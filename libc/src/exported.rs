//! Names that C knows.

/// Makes these functions the ones that a program in C calls by their names. In tests they are called
/// `duffos_` and that: the test itself is a program with a C library, which has the names already.
///
/// They are all `unsafe`, for the reason that the head of this crate gives.
macro_rules! exported {
    ($($(#[$attribute:meta])*
       fn $name:ident($($argument:ident: $kind:ty),* $(,)?) $(-> $result:ty)? $body:block)*) => {$(
        $(#[$attribute])*
        #[cfg_attr(not(test), unsafe(no_mangle))]
        #[cfg_attr(test, unsafe(export_name = concat!("duffos_", stringify!($name))))]
        pub(crate) unsafe extern "C" fn $name($($argument: $kind),*) $(-> $result)? $body
    )*};
}
