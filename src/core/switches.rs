/// Three global switches owned by core:
/// - Dispatch switch
/// - Transit page switch
/// - Exit page switch
#[allow(dead_code)]
pub struct Switches {
    /// Global dispatch switch (default: false, no dispatch)
    dispatch: bool,
    /// Global transit page switch (default: true, enabled)
    transit_page: bool,
    /// Global exit page switch (default: true, enabled)
    exit_page: bool,
}

impl Switches {
    pub fn new() -> Self {
        Self {
            dispatch: false,
            transit_page: true,
            exit_page: true,
        }
    }
}

impl Default for Switches {
    fn default() -> Self {
        Self::new()
    }
}
