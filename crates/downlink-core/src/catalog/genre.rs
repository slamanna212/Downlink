//! Guide genre buckets: map a programme's raw guide categories (XMLTV `<category>`) onto one
//! colour bucket for the guide grid. Pure and table-driven.
//!
//! Each category string is split into tokens (`, / ;`). A token picks the bucket whose alias
//! matches it as the longest whole-word phrase, so "Science fiction" is Sci-Fi, not Educational,
//! and "Sports talk" is Sports, not Reality. Across tokens the bucket **priority** decides, so
//! the order a feed lists its categories never changes the colour. Movies outrank the story
//! genres (a comedy film is a film), but not kids, sports, news or documentary. The user's own rules
//! (`category contains X → genre`) are checked first; disabled buckets are skipped.

use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Genre {
    Kids,
    Sports,
    News,
    Documentary,
    Movie,
    Educational,
    Reality,
    Music,
    SciFi,
    Drama,
    Comedy,
}

impl Genre {
    /// Priority order: the first bucket any token matches wins.
    pub const ALL: [Genre; 11] = [
        Genre::Kids,
        Genre::Sports,
        Genre::News,
        Genre::Documentary,
        Genre::Movie,
        Genre::Educational,
        Genre::Reality,
        Genre::Music,
        Genre::SciFi,
        Genre::Drama,
        Genre::Comedy,
    ];

    /// Buckets that are on when the user has not chosen.
    pub const DEFAULT_ON: [Genre; 4] = [Genre::Sports, Genre::Movie, Genre::Kids, Genre::News];

    /// Stable key, shared with the UI (`--dl-genre-<key>`).
    pub fn key(self) -> &'static str {
        match self {
            Genre::Kids => "kids",
            Genre::Sports => "sports",
            Genre::News => "news",
            Genre::Documentary => "documentary",
            Genre::Educational => "educational",
            Genre::Reality => "reality",
            Genre::Music => "music",
            Genre::SciFi => "scifi",
            Genre::Drama => "drama",
            Genre::Comedy => "comedy",
            Genre::Movie => "movie",
        }
    }

    pub fn from_key(k: &str) -> Option<Genre> {
        Genre::ALL.into_iter().find(|g| g.key() == k)
    }

    /// Lowercase alias phrases, matched as whole words inside a token.
    fn aliases(self) -> &'static [&'static str] {
        match self {
            Genre::Kids => &[
                "kids",
                "kid",
                "children",
                "childrens",
                "children s",
                "animated",
                "animation",
                "cartoon",
                "cartoons",
                "family",
                "preschool",
                "jeunesse",
                "infantil",
                "niños",
                "kinder",
                "kindersendung",
                "zeichentrick",
                "dessin animé",
            ],
            Genre::Sports => &[
                "sport",
                "sports",
                "sports event",
                "sports non event",
                "sports talk",
                "action sports",
                "football",
                "soccer",
                "basketball",
                "baseball",
                "hockey",
                "tennis",
                "golf",
                "boxing",
                "mma",
                "wrestling",
                "auto racing",
                "motorsport",
                "motorsports",
                "racing",
                "cricket",
                "rugby",
                "olympics",
                "volleyball",
                "cycling",
                "athletics",
                "nfl",
                "nba",
                "mlb",
                "nhl",
                "ncaa",
                "fútbol",
                "futbol",
                "fußball",
                "fussball",
                "deportes",
                "deporte",
                "calcio",
            ],
            Genre::News => &[
                "news",
                "newsmagazine",
                "current affairs",
                "weather",
                "politics",
                "public affairs",
                "community",
                "financial",
                "business",
                "noticias",
                "nachrichten",
                "actualités",
                "notizie",
            ],
            Genre::Documentary => &[
                "documentary",
                "documentaries",
                "docuseries",
                "biography",
                "history",
                "nature",
                "animals",
                "wildlife",
                "dokumentation",
                "doku",
                "documental",
                "documentaire",
            ],
            Genre::Educational => &[
                "educational",
                "education",
                "science",
                "technology",
                "health",
                "self improvement",
                "how to",
                "instructional",
                "bildung",
                "educativo",
            ],
            Genre::Reality => &[
                "reality",
                "competition reality",
                "game show",
                "talk",
                "talk show",
                "shopping",
                "paid programming",
                "dating",
                "cooking",
                "travel",
                "home improvement",
                "house",
                "garden",
                "consumer",
                "lifestyle",
                "auto",
                "auction",
                "collectibles",
                "telerrealidad",
            ],
            Genre::Music => &[
                "music",
                "musical",
                "concert",
                "music video",
                "musik",
                "música",
                "musique",
            ],
            Genre::SciFi => &[
                "science fiction",
                "sci fi",
                "scifi",
                "fantasy",
                "supernatural",
                "horror",
                "paranormal",
                "ciencia ficción",
            ],
            Genre::Drama => &[
                "drama",
                "crime drama",
                "soap",
                "soap opera",
                "thriller",
                "mystery",
                "crime",
                "suspense",
                "romance",
                "western",
                "telenovela",
                "melodrama",
            ],
            Genre::Comedy => &[
                "comedy", "sitcom", "stand up", "standup", "parody", "satire", "comedia",
                "comédie", "komödie",
            ],
            Genre::Movie => &[
                "movie",
                "movies",
                "film",
                "feature film",
                "tv movie",
                "cinema",
                "cine",
                "película",
                "spielfilm",
            ],
        }
    }
}

/// The user's genre settings that decide classification (colours are the UI's business).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideRules {
    enabled: [bool; 11],
    /// `(lowercase needle, genre)`, checked in order before the built-in buckets.
    custom: Vec<(String, Genre)>,
}

impl Default for GuideRules {
    fn default() -> Self {
        let mut enabled = [false; 11];
        for g in Genre::DEFAULT_ON {
            enabled[Self::idx(g)] = true;
        }
        Self {
            enabled,
            custom: Vec::new(),
        }
    }
}

impl GuideRules {
    fn idx(g: Genre) -> usize {
        Genre::ALL.iter().position(|x| *x == g).unwrap_or(0)
    }

    pub fn is_enabled(&self, g: Genre) -> bool {
        self.enabled[Self::idx(g)]
    }

    pub fn set_enabled(&mut self, g: Genre, on: bool) {
        self.enabled[Self::idx(g)] = on;
    }

    pub fn push_rule(&mut self, needle: &str, g: Genre) {
        let n = needle.trim().to_lowercase();
        if !n.is_empty() {
            self.custom.push((n, g));
        }
    }

    /// From the settings blob: `guide.genres.<key>.enabled` and
    /// `guide.genreRules: [{ match, genre }]`. Anything missing or malformed keeps its default.
    pub fn from_settings(settings: &Value) -> Self {
        let mut r = Self::default();
        let Some(guide) = settings.get("guide") else {
            return r;
        };
        if let Some(genres) = guide.get("genres").and_then(Value::as_object) {
            for (k, v) in genres {
                if let (Some(g), Some(on)) = (
                    Genre::from_key(k),
                    v.get("enabled").and_then(Value::as_bool),
                ) {
                    r.set_enabled(g, on);
                }
            }
        }
        if let Some(rules) = guide.get("genreRules").and_then(Value::as_array) {
            for rule in rules.iter().take(200) {
                if let (Some(m), Some(g)) = (
                    rule.get("match").and_then(Value::as_str),
                    rule.get("genre")
                        .and_then(Value::as_str)
                        .and_then(Genre::from_key),
                ) {
                    r.push_rule(m, g);
                }
            }
        }
        r
    }

    /// The bucket for a programme's categories, or `None`.
    pub fn classify<S: AsRef<str>>(&self, categories: &[S]) -> Option<Genre> {
        if categories.is_empty() {
            return None;
        }
        let lowered: Vec<String> = categories
            .iter()
            .map(|c| c.as_ref().to_lowercase())
            .collect();
        for (needle, g) in &self.custom {
            if self.is_enabled(*g) && lowered.iter().any(|c| c.contains(needle.as_str())) {
                return Some(*g);
            }
        }
        let mut best: Option<Genre> = None;
        for c in &lowered {
            for token in c.split([',', '/', ';']) {
                if let Some(g) = self.token_genre(token) {
                    best = Some(best.map_or(g, |b| b.min(g)));
                }
            }
        }
        best
    }

    /// The enabled bucket whose alias is the longest whole-word match in `token`.
    fn token_genre(&self, token: &str) -> Option<Genre> {
        let words = normalize(token);
        if words.is_empty() {
            return None;
        }
        let hay = format!(" {words} ");
        let mut best: Option<(usize, Genre)> = None;
        for g in Genre::ALL {
            for a in g.aliases() {
                if a.len() > best.map_or(0, |b| b.0) && hay.contains(&format!(" {a} ")) {
                    best = Some((a.len(), g));
                }
            }
        }
        best.map(|b| b.1).filter(|g| self.is_enabled(*g))
    }
}

/// Lowercase words separated by single spaces; punctuation (other than letters and digits)
/// becomes a space, so "Sports non-event" reads "sports non event".
fn normalize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_on() -> GuideRules {
        let mut r = GuideRules::default();
        for g in Genre::ALL {
            r.set_enabled(g, true);
        }
        r
    }

    #[test]
    fn defaults_cover_four_buckets() {
        let r = GuideRules::default();
        assert_eq!(r.classify(&["Series", "Sports event"]), Some(Genre::Sports));
        assert_eq!(r.classify(&["Movie", "Comedy"]), Some(Genre::Movie));
        assert_eq!(r.classify(&["Children", "Animated"]), Some(Genre::Kids));
        assert_eq!(r.classify(&["Newsmagazine"]), Some(Genre::News));
        assert_eq!(
            r.classify(&["Series", "Episode", "Sitcom"]),
            None,
            "comedy off"
        );
        assert_eq!(r.classify::<&str>(&[]), None);
    }

    #[test]
    fn priority_beats_feed_order() {
        let r = all_on();
        assert_eq!(r.classify(&["Comedy", "Children"]), Some(Genre::Kids));
        assert_eq!(r.classify(&["Children", "Comedy"]), Some(Genre::Kids));
        // A film stays a film whatever its story genre; a kids film is kids.
        assert_eq!(r.classify(&["Feature Film", "Drama"]), Some(Genre::Movie));
        assert_eq!(r.classify(&["Comedy", "Movie"]), Some(Genre::Movie));
        assert_eq!(r.classify(&["Movie", "Children"]), Some(Genre::Kids));
        assert_eq!(
            r.classify(&["Documentary", "Movie"]),
            Some(Genre::Documentary)
        );
    }

    #[test]
    fn longest_whole_word_match_per_token() {
        let r = all_on();
        assert_eq!(r.classify(&["Science fiction"]), Some(Genre::SciFi));
        assert_eq!(r.classify(&["Science"]), Some(Genre::Educational));
        assert_eq!(r.classify(&["Sports talk"]), Some(Genre::Sports));
        assert_eq!(r.classify(&["Sports non-event"]), Some(Genre::Sports));
        assert_eq!(r.classify(&["Competition Reality"]), Some(Genre::Reality));
        assert_eq!(r.classify(&["House/garden"]), Some(Genre::Reality));
        assert_eq!(r.classify(&["How-to"]), Some(Genre::Educational));
        assert_eq!(
            r.classify(&["Episode", "Series", "Auto"]),
            Some(Genre::Reality)
        );
        assert_eq!(r.classify(&["Auto racing"]), Some(Genre::Sports));
        assert_eq!(
            r.classify(&["Self improvement", "Health"]),
            Some(Genre::Educational)
        );
        // Whole words only: no "cine" inside "medicine", no "talk" inside "talkies".
        assert_eq!(r.classify(&["Medicine"]), None);
        assert_eq!(r.classify(&["Talkies"]), None);
        assert_eq!(r.classify(&["Children's"]), Some(Genre::Kids));
    }

    #[test]
    fn multilingual_aliases() {
        let r = all_on();
        assert_eq!(r.classify(&["Fußball"]), Some(Genre::Sports));
        assert_eq!(r.classify(&["Noticias"]), Some(Genre::News));
        assert_eq!(r.classify(&["Zeichentrick"]), Some(Genre::Kids));
        assert_eq!(r.classify(&["Spielfilm"]), Some(Genre::Movie));
    }

    #[test]
    fn disabled_bucket_falls_through() {
        let mut r = all_on();
        r.set_enabled(Genre::Kids, false);
        assert_eq!(r.classify(&["Children", "Comedy"]), Some(Genre::Comedy));
        assert_eq!(r.classify(&["Children"]), None);
    }

    #[test]
    fn custom_rules_first_and_respect_disabled() {
        let mut r = GuideRules::default();
        r.push_rule("Curling", Genre::Sports);
        r.push_rule("cooking", Genre::Kids);
        assert_eq!(r.classify(&["Curling championship"]), Some(Genre::Sports));
        assert_eq!(
            r.classify(&["Cooking", "News"]),
            Some(Genre::Kids),
            "rule beats bucket"
        );
        r.set_enabled(Genre::Kids, false);
        assert_eq!(r.classify(&["Cooking", "News"]), Some(Genre::News));
    }

    #[test]
    fn from_settings_reads_toggles_and_rules() {
        let v = serde_json::json!({
            "guide": {
                "genres": { "comedy": { "enabled": true }, "news": { "enabled": false },
                            "bogus": { "enabled": true }, "kids": { "enabled": "yes" } },
                "genreRules": [ { "match": "anime", "genre": "scifi" },
                                { "match": "", "genre": "news" },
                                { "match": "x", "genre": "nope" } ]
            }
        });
        let r = GuideRules::from_settings(&v);
        assert!(r.is_enabled(Genre::Comedy));
        assert!(!r.is_enabled(Genre::News));
        assert!(
            r.is_enabled(Genre::Kids),
            "malformed value keeps the default"
        );
        assert_eq!(r.custom.len(), 1);
        // The rule's genre is off by default, so it does not apply.
        assert_eq!(r.classify(&["Anime"]), None);
        assert_eq!(
            GuideRules::from_settings(&serde_json::json!({})),
            GuideRules::default()
        );
    }

    #[test]
    fn keys_round_trip() {
        for g in Genre::ALL {
            assert_eq!(Genre::from_key(g.key()), Some(g));
        }
    }
}
