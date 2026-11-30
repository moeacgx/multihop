//! Device, system and platform from the User-Agent, for the recent-visitor table. Keyword
//! matching only: a User-Agent can say anything, so these are labels for orientation, not facts.
//!
//! Order matters. The platform is decided first (crawler, then WeChat and QQ, then a browser),
//! then the system (Android before Linux, iOS before macOS), then the device (tablet before
//! phone, because a tablet's User-Agent often says "Mobile" too).

use crate::storage::VisitKind;

use super::bot_detect;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UaInfo {
    /// 电脑、手机、平板 or 未知
    pub device: &'static str,
    /// Windows、macOS、iOS、Android、Linux or 未知
    pub os: &'static str,
    /// 微信、QQ、浏览器、爬虫 or 未知
    pub platform: &'static str,
}

/// The labels of a missing User-Agent
pub const UNKNOWN: UaInfo = UaInfo {
    device: "未知",
    os: "未知",
    platform: "未知",
};

fn any(ua: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| ua.contains(n))
}

/// Parse a User-Agent. Missing or empty gives `UNKNOWN`.
pub fn parse(user_agent: Option<&str>) -> UaInfo {
    let Some(raw) = user_agent.map(str::trim).filter(|ua| !ua.is_empty()) else {
        return UNKNOWN;
    };
    let ua = raw.to_lowercase();
    let platform = platform(&ua, raw);
    UaInfo {
        device: device(&ua, platform),
        os: os(&ua),
        platform,
    }
}

fn platform(ua: &str, raw: &str) -> &'static str {
    if bot_detect::classify(Some(raw)) == VisitKind::Bot {
        return "爬虫";
    }
    if any(ua, &["micromessenger", "wechat", "weixin"]) {
        return "微信";
    }
    if any(ua, &["qq/", "qqbrowser"]) {
        return "QQ";
    }
    "浏览器"
}

fn os(ua: &str) -> &'static str {
    if any(ua, &["android"]) {
        "Android"
    } else if any(ua, &["iphone", "ipad", "ipod"]) {
        "iOS"
    } else if any(ua, &["windows"]) {
        "Windows"
    } else if any(ua, &["macintosh", "mac os x"]) {
        "macOS"
    } else if any(ua, &["linux", "x11"]) {
        "Linux"
    } else {
        "未知"
    }
}

fn device(ua: &str, platform: &'static str) -> &'static str {
    if platform == "爬虫" {
        return "未知";
    }
    if any(ua, &["ipad", "tablet", "kindle", "silk/"]) {
        return "平板";
    }
    if any(ua, &["iphone", "ipod", "mobile", "android"]) {
        return "手机";
    }
    if any(
        ua,
        &["windows", "macintosh", "mac os x", "linux", "x11", "cros"],
    ) {
        return "电脑";
    }
    "未知"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_chrome_is_a_computer_browser() {
        let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
        assert_eq!(
            parse(Some(ua)),
            UaInfo {
                device: "电脑",
                os: "Windows",
                platform: "浏览器"
            }
        );
    }

    #[test]
    fn iphone_wechat_is_a_phone_on_ios_in_wechat() {
        let ua = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 MicroMessenger/8.0.44(0x18002c2b) NetType/WIFI Language/zh_CN";
        assert_eq!(
            parse(Some(ua)),
            UaInfo {
                device: "手机",
                os: "iOS",
                platform: "微信"
            }
        );
    }

    #[test]
    fn android_qq_is_a_phone_on_android_in_qq() {
        let ua = "Mozilla/5.0 (Linux; U; Android 13; zh-cn; Mi 11 Build/TKQ1.221114.001) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/116.0.0.0 Mobile Safari/537.36 QQ/8.9.78.612";
        assert_eq!(
            parse(Some(ua)),
            UaInfo {
                device: "手机",
                os: "Android",
                platform: "QQ"
            }
        );
    }

    #[test]
    fn ipad_safari_is_a_tablet_on_ios_in_a_browser() {
        let ua = "Mozilla/5.0 (iPad; CPU OS 17_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.2 Mobile/15E148 Safari/604.1";
        assert_eq!(
            parse(Some(ua)),
            UaInfo {
                device: "平板",
                os: "iOS",
                platform: "浏览器"
            }
        );
    }

    #[test]
    fn googlebot_is_a_crawler_without_a_device() {
        let ua = "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)";
        assert_eq!(
            parse(Some(ua)),
            UaInfo {
                device: "未知",
                os: "未知",
                platform: "爬虫"
            }
        );
    }

    #[test]
    fn a_missing_user_agent_is_unknown() {
        assert_eq!(parse(None), UNKNOWN);
        assert_eq!(parse(Some("  ")), UNKNOWN);
    }
}
