//! Tells a person from a crawler by the User-Agent header. This is a heuristic: a crawler can
//! send any User-Agent, and a rare browser can contain one of the words below. The page says so.
//!
//! The rules are plain lists, matched without regard to case, so adding a crawler is one line.

use crate::storage::VisitKind;

/// Search engines and site crawlers
const SEARCH_ENGINES: &[&str] = &[
    "googlebot",
    "bingbot",
    "baiduspider",
    "yandex",
    "360spider",
    "bytespider",
    "petalbot",
    "applebot",
    "duckduckbot",
    "yisouspider",
    "ahrefsbot",
    "semrushbot",
    "mj12bot",
    "dotbot",
    "gptbot",
    "claudebot",
    "ccbot",
];

/// Link previews of social and chat apps
const LINK_PREVIEWS: &[&str] = &[
    "facebookexternalhit",
    "twitterbot",
    "slackbot",
    "telegrambot",
    "whatsapp",
    "discordbot",
    "linkedinbot",
    "skypeuripreview",
];

/// Scripts, HTTP libraries and headless browsers
const TOOLS: &[&str] = &[
    "curl",
    "wget",
    "python-requests",
    "python-urllib",
    "go-http-client",
    "okhttp",
    "java/",
    "libwww",
    "httpclient",
    "axios",
    "node-fetch",
    "postman",
    "headlesschrome",
    "phantomjs",
    "scrapy",
];

/// Words that give a crawler away whatever its name. Checked last.
const GENERIC: &[&str] = &["bot", "spider", "crawler", "crawl", "slurp"];

/// The in-app browsers of WeChat and QQ are people. They are decided before the generic words so
/// a word in their long User-Agent strings cannot turn them into crawlers.
const IN_APP_BROWSERS: &[&str] = &["micromessenger", "qq/"];

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| haystack.contains(needle))
}

/// A missing or empty User-Agent is a crawler: browsers always send one.
pub fn classify(user_agent: Option<&str>) -> VisitKind {
    let Some(ua) = user_agent.map(str::trim).filter(|ua| !ua.is_empty()) else {
        return VisitKind::Bot;
    };
    let ua = ua.to_lowercase();
    if contains_any(&ua, SEARCH_ENGINES)
        || contains_any(&ua, LINK_PREVIEWS)
        || contains_any(&ua, TOOLS)
    {
        return VisitKind::Bot;
    }
    if contains_any(&ua, IN_APP_BROWSERS) {
        return VisitKind::Human;
    }
    if contains_any(&ua, GENERIC) {
        return VisitKind::Bot;
    }
    VisitKind::Human
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHROME: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

    fn assert_all(kind: VisitKind, agents: &[&str]) {
        for ua in agents {
            assert_eq!(classify(Some(ua)), kind, "{}", ua);
        }
    }

    #[test]
    fn missing_or_empty_user_agent_is_a_crawler() {
        assert_eq!(classify(None), VisitKind::Bot);
        assert_eq!(classify(Some("")), VisitKind::Bot);
        assert_eq!(classify(Some("   ")), VisitKind::Bot);
    }

    #[test]
    fn search_engines_are_crawlers() {
        assert_all(
            VisitKind::Bot,
            &[
                "Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)",
                "Mozilla/5.0 (compatible; bingbot/2.0; +http://www.bing.com/bingbot.htm)",
                "Mozilla/5.0 (compatible; Baiduspider/2.0; +http://www.baidu.com/search/spider.html)",
                "Mozilla/5.0 (compatible; YandexBot/3.0; +http://yandex.com/bots)",
                "Mozilla/5.0 (Linux; Android 5.0) AppleWebKit/537.36 (KHTML, like Gecko) Mobile Safari/537.36 (compatible; Bytespider; spider-feedback@bytedance.com)",
                "Mozilla/5.0 (compatible; PetalBot;+https://webmaster.petalsearch.com/site/petalbot)",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_5) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/13.1.1 Safari/605.1.15 (Applebot/0.1; +http://www.apple.com/go/applebot)",
                "DuckDuckBot/1.1; (+http://duckduckgo.com/duckduckbot.html)",
                "Mozilla/5.0 (compatible; AhrefsBot/7.0; +http://ahrefs.com/robot/)",
                "Mozilla/5.0 (compatible; SemrushBot/7~bl; +http://www.semrush.com/bot.html)",
                "Mozilla/5.0 (compatible; MJ12bot/v1.4.8; http://mj12bot.com/)",
                "Mozilla/5.0 (compatible; DotBot/1.2; +https://opensiteexplorer.org/dotbot)",
                "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; GPTBot/1.0; +https://openai.com/gptbot)",
                "Mozilla/5.0 AppleWebKit/537.36 (KHTML, like Gecko; compatible; ClaudeBot/1.0; +claudebot@anthropic.com)",
                "CCBot/2.0 (https://commoncrawl.org/faq/)",
                "Mozilla/5.0 (Windows NT 6.1; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/50.0.2661.102 Safari/537.36; 360Spider",
                "Mozilla/5.0 (Linux; U; Android 7.0; zh-CN; YisouSpider) AppleWebKit/537.36",
                // Sogou's crawlers all carry the word spider
                "Sogou web spider/4.0(+http://www.sogou.com/docs/help/webmasters.htm#07)",
            ],
        );
    }

    #[test]
    fn link_previews_are_crawlers() {
        assert_all(
            VisitKind::Bot,
            &[
                "facebookexternalhit/1.1 (+http://www.facebook.com/externalhit_uatext.php)",
                "Twitterbot/1.0",
                "Slackbot-LinkExpanding 1.0 (+https://api.slack.com/robots)",
                "TelegramBot (like TwitterBot)",
                "WhatsApp/2.23.20.0 A",
                "Mozilla/5.0 (compatible; Discordbot/2.0; +https://discordapp.com)",
                "LinkedInBot/1.0 (compatible; Mozilla/5.0; Apache-HttpClient +http://www.linkedin.com)",
                "Mozilla/5.0 (Windows NT 6.1; WOW64) SkypeUriPreview Preview/0.5",
            ],
        );
    }

    #[test]
    fn scripts_and_tools_are_crawlers() {
        assert_all(
            VisitKind::Bot,
            &[
                "curl/8.4.0",
                "Wget/1.21.3",
                "python-requests/2.31.0",
                "Python-urllib/3.11",
                "Go-http-client/2.0",
                "okhttp/4.12.0",
                "Java/17.0.2",
                "libwww-perl/6.67",
                "Apache-HttpClient/4.5.14 (Java/17)",
                "axios/1.6.0",
                "node-fetch/1.0 (+https://github.com/bitinn/node-fetch)",
                "PostmanRuntime/7.36.0",
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/120.0.0.0 Safari/537.36",
                "Mozilla/5.0 (Unknown; Linux x86_64) AppleWebKit/538.1 (KHTML, like Gecko) PhantomJS/2.1.1 Safari/538.1",
                "Scrapy/2.11 (+https://scrapy.org)",
            ],
        );
    }

    #[test]
    fn generic_crawler_words_are_crawlers() {
        assert_all(
            VisitKind::Bot,
            &[
                "SomeNewBot/1.0",
                "AcmeSpider/2",
                "Mozilla/5.0 (compatible; MegaCrawler/3.1)",
                "site-crawl-tool",
                "Mozilla/5.0 (compatible; Yahoo! Slurp; http://help.yahoo.com/help/us/ysearch/slurp)",
                "GOOGLEBOT",
            ],
        );
    }

    #[test]
    fn ordinary_browsers_are_people() {
        assert_all(
            VisitKind::Human,
            &[
                CHROME,
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.2 Safari/605.1.15",
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.2 Mobile/15E148 Safari/604.1",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:121.0) Gecko/20100101 Firefox/121.0",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36 Edg/120.0.0.0",
                "Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36",
                // a browser whose name starts with the name of a crawler's maker
                "Mozilla/5.0 (Linux; Android 10) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/89.0 Mobile Safari/537.36 SogouMobileBrowser/5.22.8",
            ],
        );
    }

    #[test]
    fn wechat_and_qq_in_app_browsers_are_people() {
        assert_all(
            VisitKind::Human,
            &[
                "Mozilla/5.0 (iPhone; CPU iPhone OS 17_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 MicroMessenger/8.0.44(0x18002c2b) NetType/WIFI Language/zh_CN",
                "Mozilla/5.0 (Linux; Android 13; Mi 11 Build/TKQ1.221114.001; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/116.0.0.0 Mobile Safari/537.36 XWEB/1160065 MMWEBSDK/20231201 MMWEBID/1234 MicroMessenger/8.0.45.2521(0x28002D35) WeChat/arm64 Weixin NetType/WIFI Language/zh_CN ABI/arm64",
                "Mozilla/5.0 (iPhone; CPU iPhone OS 16_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 QQ/8.9.78.612 V1_IPH_SQ_8.9.78_1_APP_A Pixel/1170 SimpleUISwitch/0",
                // a phone brand with "bot" in its name inside a WeChat browser
                "Mozilla/5.0 (Linux; Android 11; CUBOT_X30) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/89.0 Mobile Safari/537.36 MicroMessenger/8.0.20",
            ],
        );
    }
}
