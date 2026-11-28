use crate::core::{JumpResult, LayerType};
use crate::storage::ExitMode;
use std::time::Duration;

/// Page display duration when show_page is true
#[allow(dead_code)] // Public API used by HTTP layer (issue #5)
pub const PAGE_DISPLAY_DURATION: Duration = Duration::from_millis(500);

/// Page action to be executed
#[allow(dead_code)] // Public API used by HTTP layer (issue #5)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageAction {
    /// Show transit page, then continue to next hostname
    ShowTransit {
        hostname: String,
        next_url: String,
        duration_ms: u64,
    },
    /// Show exit page, then jump to target directly
    ShowExitThenJump {
        hostname: String,
        target_url: String,
        duration_ms: u64,
    },
    /// Show exit page, then nest target on same hostname
    ShowExitThenNest {
        hostname: String,
        target_url: String,
        duration_ms: u64,
    },
    /// Redirect immediately without showing page
    Redirect { next_url: String },
    /// Nest target immediately on current hostname
    NestImmediate {
        hostname: String,
        target_url: String,
    },
}

/// Page layer handles page display and nesting
#[allow(dead_code)] // Public API used by HTTP layer (issue #5)
pub struct PageLayer {
    // No internal state - stateless execution
}

#[allow(dead_code)] // Public API used by HTTP layer (issue #5)
impl PageLayer {
    pub fn new() -> Self {
        Self {}
    }

    /// Convert jump results into page actions for the HTTP layer
    ///
    /// # Arguments
    /// * `results` - Jump results from JumpEngine
    /// * `exit_mode` - Exit mode for this URL (DirectJump or Nested)
    ///
    /// # Returns
    /// Vector of page actions to be executed sequentially
    pub fn plan_actions(&self, results: &[JumpResult], exit_mode: ExitMode) -> Vec<PageAction> {
        let mut actions = Vec::new();

        for (i, result) in results.iter().enumerate() {
            match result {
                JumpResult::Continue {
                    hostname,
                    show_page,
                    layer_type,
                } => match layer_type {
                    LayerType::Transit => {
                        if *show_page {
                            // Show transit page for 0.5 seconds
                            let next_url = self.build_next_url(results, i + 1);
                            actions.push(PageAction::ShowTransit {
                                hostname: hostname.clone(),
                                next_url,
                                duration_ms: PAGE_DISPLAY_DURATION.as_millis() as u64,
                            });
                        } else {
                            // Redirect immediately
                            let next_url = self.build_next_url(results, i + 1);
                            actions.push(PageAction::Redirect { next_url });
                        }
                    }
                    LayerType::Exit => {
                        // Find target from next result
                        let target_url = if let Some(JumpResult::OpenTarget { target_url }) =
                            results.get(i + 1)
                        {
                            target_url.clone()
                        } else {
                            // Should not happen - exit must be followed by OpenTarget
                            continue;
                        };

                        match exit_mode {
                            ExitMode::DirectJump => {
                                if *show_page {
                                    actions.push(PageAction::ShowExitThenJump {
                                        hostname: hostname.clone(),
                                        target_url,
                                        duration_ms: PAGE_DISPLAY_DURATION.as_millis() as u64,
                                    });
                                } else {
                                    actions.push(PageAction::Redirect {
                                        next_url: target_url,
                                    });
                                }
                            }
                            ExitMode::Nested => {
                                if *show_page {
                                    actions.push(PageAction::ShowExitThenNest {
                                        hostname: hostname.clone(),
                                        target_url,
                                        duration_ms: PAGE_DISPLAY_DURATION.as_millis() as u64,
                                    });
                                } else {
                                    actions.push(PageAction::NestImmediate {
                                        hostname: hostname.clone(),
                                        target_url,
                                    });
                                }
                            }
                        }
                    }
                },
                JumpResult::OpenTarget { target_url } => {
                    // Direct open target (no exit domain available)
                    // This is handled by the previous Continue result or as a final fallback
                    if actions.is_empty() {
                        actions.push(PageAction::Redirect {
                            next_url: target_url.clone(),
                        });
                    }
                }
            }
        }

        actions
    }

    /// Build URL for next layer in the chain
    fn build_next_url(&self, results: &[JumpResult], next_index: usize) -> String {
        if let Some(next) = results.get(next_index) {
            match next {
                JumpResult::Continue { hostname, .. } => {
                    format!("https://{}/continue", hostname)
                }
                JumpResult::OpenTarget { target_url } => target_url.clone(),
            }
        } else {
            // Should not happen in valid flow
            "https://target.com".to_string()
        }
    }
}

impl Default for PageLayer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{JumpResult, LayerType};
    use crate::storage::ExitMode;

    #[test]
    fn test_transit_page_follow_global_on() {
        let page_layer = PageLayer::new();
        let results = vec![
            JumpResult::Continue {
                hostname: "abc.transit1.com".to_string(),
                show_page: true,
                layer_type: LayerType::Transit,
            },
            JumpResult::Continue {
                hostname: "def.exit1.com".to_string(),
                show_page: true,
                layer_type: LayerType::Exit,
            },
            JumpResult::OpenTarget {
                target_url: "https://target.com".to_string(),
            },
        ];

        let actions = page_layer.plan_actions(&results, ExitMode::DirectJump);

        assert_eq!(actions.len(), 2);
        assert!(matches!(
            &actions[0],
            PageAction::ShowTransit {
                hostname,
                duration_ms: 500,
                ..
            } if hostname == "abc.transit1.com"
        ));
        assert!(matches!(
            &actions[1],
            PageAction::ShowExitThenJump {
                hostname,
                target_url,
                duration_ms: 500
            } if hostname == "def.exit1.com" && target_url == "https://target.com"
        ));
    }

    #[test]
    fn test_transit_page_force_off() {
        let page_layer = PageLayer::new();
        let results = vec![
            JumpResult::Continue {
                hostname: "abc.transit1.com".to_string(),
                show_page: false,
                layer_type: LayerType::Transit,
            },
            JumpResult::Continue {
                hostname: "def.exit1.com".to_string(),
                show_page: true,
                layer_type: LayerType::Exit,
            },
            JumpResult::OpenTarget {
                target_url: "https://target.com".to_string(),
            },
        ];

        let actions = page_layer.plan_actions(&results, ExitMode::DirectJump);

        assert_eq!(actions.len(), 2);
        assert!(matches!(&actions[0], PageAction::Redirect { .. }));
        assert!(matches!(
            &actions[1],
            PageAction::ShowExitThenJump {
                duration_ms: 500,
                ..
            }
        ));
    }

    #[test]
    fn test_exit_page_force_off_direct_jump() {
        let page_layer = PageLayer::new();
        let results = vec![
            JumpResult::Continue {
                hostname: "def.exit1.com".to_string(),
                show_page: false,
                layer_type: LayerType::Exit,
            },
            JumpResult::OpenTarget {
                target_url: "https://target.com".to_string(),
            },
        ];

        let actions = page_layer.plan_actions(&results, ExitMode::DirectJump);

        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            PageAction::Redirect { next_url } if next_url == "https://target.com"
        ));
    }

    #[test]
    fn test_nested_with_exit_page_on() {
        let page_layer = PageLayer::new();
        let results = vec![
            JumpResult::Continue {
                hostname: "def.exit1.com".to_string(),
                show_page: true,
                layer_type: LayerType::Exit,
            },
            JumpResult::OpenTarget {
                target_url: "https://target.com".to_string(),
            },
        ];

        let actions = page_layer.plan_actions(&results, ExitMode::Nested);

        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            PageAction::ShowExitThenNest {
                hostname,
                target_url,
                duration_ms: 500
            } if hostname == "def.exit1.com" && target_url == "https://target.com"
        ));
    }

    #[test]
    fn test_nested_with_exit_page_off() {
        let page_layer = PageLayer::new();
        let results = vec![
            JumpResult::Continue {
                hostname: "def.exit1.com".to_string(),
                show_page: false,
                layer_type: LayerType::Exit,
            },
            JumpResult::OpenTarget {
                target_url: "https://target.com".to_string(),
            },
        ];

        let actions = page_layer.plan_actions(&results, ExitMode::Nested);

        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            PageAction::NestImmediate {
                hostname,
                target_url
            } if hostname == "def.exit1.com" && target_url == "https://target.com"
        ));
    }

    #[test]
    fn test_no_exit_domain_direct_open() {
        let page_layer = PageLayer::new();
        let results = vec![JumpResult::OpenTarget {
            target_url: "https://target.com".to_string(),
        }];

        let actions = page_layer.plan_actions(&results, ExitMode::DirectJump);

        assert_eq!(actions.len(), 1);
        assert!(matches!(
            &actions[0],
            PageAction::Redirect { next_url } if next_url == "https://target.com"
        ));
    }
}
