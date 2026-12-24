/// The date formats that a user can choose, written as in PHP. Legacy PHP knows exactly these: its
/// pages fail for a user with any other value.
pub const DATE_FORMATS: [&str; 6] = ["Y-m-d", "Y/m/d", "d-m-Y", "d/m/Y", "m-d-Y", "m/d/Y"];

/// For visitors without an account.
pub const DEFAULT_DATE_FORMAT: &str = "Y-m-d";
