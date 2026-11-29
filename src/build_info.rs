pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn build_number() -> Option<u64> {
    option_env!("APP_BUILD_NUMBER")
        .and_then(|s| s.trim().parse::<u64>().ok())
}

pub fn build_date() -> Option<&'static str> {
    option_env!("APP_BUILD_DATE").filter(|s| !s.trim().is_empty())
}
