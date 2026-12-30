//! 100% offline heuristic & curated game auto-categorizer.
//! Zero network calls — matches normalized titles, `.exe` names, Steam AppIDs,
//! and keyword heuristics to assign a default tag to newly added games.

use crate::storage::{EntryCategory, GameEntry};

pub const CAT_SHOOTER: &str = "Shooter";
pub const CAT_COOP: &str = "Co-op";
pub const CAT_STORY: &str = "Offline / Story";
pub const CAT_COMP: &str = "Competitive";
pub const CAT_SPORTS: &str = "Sports & Racing";

fn normalize(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn push_unique(out: &mut Vec<&'static str>, cat: &'static str) {
    if !out.iter().any(|existing| existing.eq_ignore_ascii_case(cat)) {
        out.push(cat);
    }
}

fn extract_steam_appid(target: &str) -> Option<&str> {
    let lower = target.to_ascii_lowercase();
    let rest = target.get(lower.find("steam://rungameid/")? + "steam://rungameid/".len()..)?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if end > 0 { Some(&rest[..end]) } else { None }
}

/// Curated Steam AppID mappings (fast exact match).
fn classify_steam_appid(appid: &str, out: &mut Vec<&'static str>) {
    match appid {
        "730" | "10" | "240" | "1172470" | "2357570" | "359550" | "2767030" | "578080" | "440" => {
            push_unique(out, CAT_SHOOTER);
            push_unique(out, CAT_COMP);
        }
        "1938090" | "2923300" | "1238840" | "1238810" | "1517290" => {
            push_unique(out, CAT_SHOOTER);
        }
        "782330" | "379720" => {
            push_unique(out, CAT_SHOOTER);
            push_unique(out, CAT_STORY);
        }
        "1085660" | "1240440" | "976730" | "230410" | "553850" | "550" | "500" | "548430"
        | "218620" | "1272080" => {
            push_unique(out, CAT_SHOOTER);
            push_unique(out, CAT_COOP);
        }
        "1966720" | "739630" | "1426210" | "892970" | "105600" | "728880" | "677160"
        | "1393690" | "2296990" => {
            push_unique(out, CAT_COOP);
        }
        "620" | "271590" | "3240220" | "1086940" => {
            push_unique(out, CAT_STORY);
            push_unique(out, CAT_COOP);
        }
        "1091500" | "292030" | "1174180" | "1245620" | "814380" | "374320" | "1593500"
        | "2322010" | "1817070" | "1817190" | "2651280" | "489830" | "377160" | "1151640"
        | "367520" | "1145360" | "1145350" | "2050650" | "883710" | "1196590" | "870780"
        | "108710" | "208650" | "200260" | "2215430" | "2358720" => {
            push_unique(out, CAT_STORY);
        }
        "570" | "1364780" | "1778820" | "291550" => {
            push_unique(out, CAT_COMP);
        }
        "252950" => {
            push_unique(out, CAT_COMP);
            push_unique(out, CAT_SPORTS);
        }
        "2195250" | "2669320" | "1665460" | "1551360" | "1293830" | "244210" | "805550"
        | "2488620" | "2108330" | "1846380" | "1222680" => {
            push_unique(out, CAT_SPORTS);
        }
        _ => {}
    }
}

/// Curated normalized title/exe patterns: `(normalized_substring, categories)`.
const CURATED_RULES: &[(&str, &[&str])] = &[
    // Shooter
    ("valorant", &[CAT_SHOOTER, CAT_COMP]),
    ("counterstrike", &[CAT_SHOOTER, CAT_COMP]),
    ("cs2", &[CAT_SHOOTER, CAT_COMP]),
    ("csgo", &[CAT_SHOOTER, CAT_COMP]),
    ("fortnite", &[CAT_SHOOTER, CAT_COMP]),
    ("apexlegends", &[CAT_SHOOTER, CAT_COMP]),
    ("r5apex", &[CAT_SHOOTER, CAT_COMP]),
    ("overwatch", &[CAT_SHOOTER, CAT_COMP]),
    ("rainbowsix", &[CAT_SHOOTER, CAT_COMP]),
    ("r6siege", &[CAT_SHOOTER, CAT_COMP]),
    ("marvelrivals", &[CAT_SHOOTER, CAT_COMP]),
    ("pubg", &[CAT_SHOOTER, CAT_COMP]),
    ("escapefromtarkov", &[CAT_SHOOTER, CAT_COMP]),
    ("callofduty", &[CAT_SHOOTER]),
    ("warzone", &[CAT_SHOOTER, CAT_COMP]),
    ("modernwarfare", &[CAT_SHOOTER]),
    ("blackops", &[CAT_SHOOTER]),
    ("battlefield", &[CAT_SHOOTER]),
    ("doom", &[CAT_SHOOTER, CAT_STORY]),
    ("halo", &[CAT_SHOOTER, CAT_COOP]),
    ("destiny", &[CAT_SHOOTER, CAT_COOP]),
    ("warframe", &[CAT_SHOOTER, CAT_COOP]),
    ("teamfortress", &[CAT_SHOOTER, CAT_COMP]),
    ("thefinals", &[CAT_SHOOTER, CAT_COMP]),
    ("borderlands", &[CAT_SHOOTER, CAT_COOP]),
    ("titanfall", &[CAT_SHOOTER, CAT_STORY]),
    ("bioshock", &[CAT_SHOOTER, CAT_STORY]),
    ("wolfenstein", &[CAT_SHOOTER, CAT_STORY]),
    ("metroexodus", &[CAT_SHOOTER, CAT_STORY]),
    ("stalker", &[CAT_SHOOTER, CAT_STORY]),
    ("xdefiant", &[CAT_SHOOTER, CAT_COMP]),
    ("readyornot", &[CAT_SHOOTER, CAT_COOP]),
    // Co-op
    ("wewerehere", &[CAT_COOP]),
    ("ittakestwo", &[CAT_COOP]),
    ("splitfiction", &[CAT_COOP]),
    ("awayout", &[CAT_COOP]),
    ("lethalcompany", &[CAT_COOP]),
    ("helldivers", &[CAT_SHOOTER, CAT_COOP]),
    ("left4dead", &[CAT_SHOOTER, CAT_COOP]),
    ("back4blood", &[CAT_SHOOTER, CAT_COOP]),
    ("phasmophobia", &[CAT_COOP]),
    ("deeprockgalactic", &[CAT_SHOOTER, CAT_COOP]),
    ("portal2", &[CAT_COOP, CAT_STORY]),
    ("minecraft", &[CAT_COOP]),
    ("terraria", &[CAT_COOP]),
    ("valheim", &[CAT_COOP]),
    ("overcooked", &[CAT_COOP]),
    ("payday", &[CAT_SHOOTER, CAT_COOP]),
    ("gtaonline", &[CAT_COOP]),
    ("grandtheftautov", &[CAT_STORY, CAT_COOP]),
    ("gtav", &[CAT_STORY, CAT_COOP]),
    ("seaofthieves", &[CAT_COOP]),
    ("amongus", &[CAT_COOP]),
    ("devour", &[CAT_COOP]),
    ("contentwarning", &[CAT_COOP]),
    ("peak", &[CAT_COOP]),
    ("repo", &[CAT_COOP]),
    ("riskofrain", &[CAT_COOP]),
    ("monsterhunter", &[CAT_COOP]),
    ("palworld", &[CAT_COOP]),
    ("stardewvalley", &[CAT_COOP]),
    ("dontstarvetogether", &[CAT_COOP]),
    ("theforest", &[CAT_COOP]),
    ("sonsoftheforest", &[CAT_COOP]),
    ("grounded", &[CAT_COOP]),
    ("raft", &[CAT_COOP]),
    ("cuphead", &[CAT_COOP, CAT_STORY]),
    // Offline / Story
    ("spiderman", &[CAT_STORY]),
    ("thewitcher", &[CAT_STORY]),
    ("witcher3", &[CAT_STORY]),
    ("cyberpunk", &[CAT_STORY]),
    ("reddeadredemption", &[CAT_STORY]),
    ("rdr2", &[CAT_STORY]),
    ("eldenring", &[CAT_STORY]),
    ("godofwar", &[CAT_STORY]),
    ("skyrim", &[CAT_STORY]),
    ("elderscrolls", &[CAT_STORY]),
    ("fallout", &[CAT_STORY]),
    ("hollowknight", &[CAT_STORY]),
    ("silksong", &[CAT_STORY]),
    ("hades", &[CAT_STORY]),
    ("sekiro", &[CAT_STORY]),
    ("darksouls", &[CAT_STORY]),
    ("residentevil", &[CAT_STORY]),
    ("assassinscreed", &[CAT_STORY]),
    ("batmanarkham", &[CAT_STORY]),
    ("arkhamknight", &[CAT_STORY]),
    ("arkhamcity", &[CAT_STORY]),
    ("arkhamasylum", &[CAT_STORY]),
    ("alanwake", &[CAT_STORY]),
    ("control", &[CAT_STORY]),
    ("ghostoftsushima", &[CAT_STORY]),
    ("thelastofus", &[CAT_STORY]),
    ("uncharted", &[CAT_STORY]),
    ("horizonzerodawn", &[CAT_STORY]),
    ("horizonforbidden", &[CAT_STORY]),
    ("blackmyth", &[CAT_STORY]),
    ("wukong", &[CAT_STORY]),
    ("baldursgate", &[CAT_STORY, CAT_COOP]),
    ("liesofp", &[CAT_STORY]),
    ("starfield", &[CAT_STORY]),
    ("jedisurvivor", &[CAT_STORY]),
    ("jedifallenorder", &[CAT_STORY]),
    ("detroitbecomehuman", &[CAT_STORY]),
    ("lifeisstrange", &[CAT_STORY]),
    ("deathstranding", &[CAT_STORY]),
    ("subnautica", &[CAT_STORY]),
    ("outerwilds", &[CAT_STORY]),
    ("undertale", &[CAT_STORY]),
    ("celeste", &[CAT_STORY]),
    ("deadcells", &[CAT_STORY]),
    ("silenthill", &[CAT_STORY]),
    ("hogwartslegacy", &[CAT_STORY]),
    ("daysgone", &[CAT_STORY]),
    ("dishonored", &[CAT_STORY]),
    ("deusex", &[CAT_STORY]),
    ("masseffect", &[CAT_STORY]),
    ("dragonage", &[CAT_STORY]),
    ("persona", &[CAT_STORY]),
    ("finalfantasy", &[CAT_STORY]),
    ("plaguetale", &[CAT_STORY]),
    ("clairobscur", &[CAT_STORY]),
    ("expedition33", &[CAT_STORY]),
    // Competitive
    ("leagueoflegends", &[CAT_COMP]),
    ("dota2", &[CAT_COMP]),
    ("rocketleague", &[CAT_COMP, CAT_SPORTS]),
    ("streetfighter", &[CAT_COMP]),
    ("tekken", &[CAT_COMP]),
    ("mortalkombat", &[CAT_COMP]),
    ("brawlhalla", &[CAT_COMP]),
    ("multiversus", &[CAT_COMP]),
    ("guiltygear", &[CAT_COMP]),
    ("starcraft", &[CAT_COMP]),
    ("ageofempires", &[CAT_COMP]),
    ("hearthstone", &[CAT_COMP]),
    ("teamfighttactics", &[CAT_COMP]),
    ("deadlock", &[CAT_COMP, CAT_SHOOTER]),
    ("chess", &[CAT_COMP]),
    ("rematch", &[CAT_COMP, CAT_SPORTS]),
    // Sports & Racing
    ("easportsfc", &[CAT_SPORTS]),
    ("fc24", &[CAT_SPORTS]),
    ("fc25", &[CAT_SPORTS]),
    ("fc26", &[CAT_SPORTS]),
    ("fifa", &[CAT_SPORTS]),
    ("efootball", &[CAT_SPORTS]),
    ("pes20", &[CAT_SPORTS]),
    ("nba2k", &[CAT_SPORTS]),
    ("madden", &[CAT_SPORTS]),
    ("forzahorizon", &[CAT_SPORTS]),
    ("forzamotorsport", &[CAT_SPORTS]),
    ("f12", &[CAT_SPORTS]),
    ("needforspeed", &[CAT_SPORTS]),
    ("nfs", &[CAT_SPORTS]),
    ("assettocorsa", &[CAT_SPORTS]),
    ("iracing", &[CAT_SPORTS]),
    ("granturismo", &[CAT_SPORTS]),
    ("thecrew", &[CAT_SPORTS]),
    ("dirtrally", &[CAT_SPORTS]),
    ("trackmania", &[CAT_SPORTS, CAT_COMP]),
    ("ridersrepublic", &[CAT_SPORTS]),
    ("wwe2k", &[CAT_SPORTS]),
];

/// Classifies a single `GameEntry` offline and returns 1+ matching category names.
pub fn classify_entry(entry: &GameEntry) -> Vec<String> {
    if entry.category == EntryCategory::Launcher {
        return Vec::new();
    }

    let mut out: Vec<&'static str> = Vec::new();

    if let Some(appid) = extract_steam_appid(&entry.target) {
        classify_steam_appid(appid, &mut out);
    }

    let title_n = normalize(&entry.title);
    let exe_n = entry
        .exe_name
        .as_deref()
        .map(normalize)
        .unwrap_or_default();
    let target_n = normalize(&entry.target);

    for &(pattern, cats) in CURATED_RULES {
        let hit = title_n.contains(pattern)
            || (!exe_n.is_empty() && exe_n.contains(pattern))
            || (!pattern.eq_ignore_ascii_case("peak")
                && !pattern.eq_ignore_ascii_case("repo")
                && target_n.contains(pattern));
        if hit {
            for &c in cats {
                push_unique(&mut out, c);
            }
        }
    }

    if out.is_empty() {
        let hay = format!(
            "{} {} {}",
            entry.title.to_ascii_lowercase(),
            entry.exe_name.as_deref().unwrap_or(""),
            entry.target.to_ascii_lowercase()
        );
        if hay.contains("co-op") || hay.contains("coop") || hay.contains("together") || hay.contains("friends") {
            push_unique(&mut out, CAT_COOP);
        }
        if hay.contains("fps") || hay.contains("shooter") || hay.contains("sniper") || hay.contains("strike") || hay.contains("battle royale") {
            push_unique(&mut out, CAT_SHOOTER);
        }
        if hay.contains("racing") || hay.contains("rally") || hay.contains("drift") || hay.contains("soccer") || hay.contains("football") || hay.contains("basket") || hay.contains("motorsport") || hay.contains("formula") {
            push_unique(&mut out, CAT_SPORTS);
        }
        if hay.contains("esports") || hay.contains("ranked") || hay.contains("arena") || hay.contains("versus") || hay.contains("moba") {
            push_unique(&mut out, CAT_COMP);
        }
        if hay.contains("remastered") || hay.contains("definitive edition") || hay.contains("director's cut") || hay.contains("chapter") || hay.contains("chronicles") || hay.contains("edition") || hay.contains("story") {
            push_unique(&mut out, CAT_STORY);
        }
    }

    out.into_iter().map(str::to_string).collect()
}

/// Applies offline auto-categorization to a newly added game if it has no manual tags yet.
pub fn categorize_new_entry(entry: &mut GameEntry) -> bool {
    if entry.manual_tags || entry.category != EntryCategory::Game {
        return false;
    }
    if !entry.tags.is_empty()
        || entry
            .tag
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    {
        return false;
    }
    let cats = classify_entry(entry);
    if cats.is_empty() {
        return false;
    }
    entry.tag = cats.first().cloned();
    entry.tags = cats;
    true
}

/// Auto-categorizes all library games that do NOT have `manual_tags == true`.
pub fn categorize_library(entries: &mut [GameEntry]) -> usize {
    let mut updated = 0usize;
    for entry in entries.iter_mut() {
        if entry.manual_tags || entry.category != EntryCategory::Game {
            continue;
        }
        let cats = classify_entry(entry);
        if cats.is_empty() {
            continue;
        }
        if entry.tags != cats {
            entry.tag = cats.first().cloned();
            entry.tags = cats;
            updated += 1;
        }
    }
    updated
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(title: &str, target: &str) -> GameEntry {
        GameEntry {
            id: "test".into(),
            title: title.into(),
            target: target.into(),
            args: String::new(),
            working_dir: None,
            icon_path: None,
            icon_index: 0,
            category: EntryCategory::Game,
            accent_rgb: [56, 189, 248],
            is_uri: target.contains("://"),
            exe_name: None,
            tracked_process: None,
            tag: None,
            tags: Vec::new(),
            manual_tags: false,
            pinned: false,
            notes: String::new(),
            run_as_admin: false,
            high_priority: false,
            allow_multi_instance: false,
            save_dir: None,
            auto_close_launcher: None,
            total_play_secs: 0,
            last_played_unix: None,
            launch_count: 0,
            stack_items: Vec::new(),
        }
    }

    #[test]
    fn classifies_steam_and_title_offline_without_overwriting_existing_tag() {
        let mut r6 = sample("Unknown Title", "steam://rungameid/359550");
        assert!(categorize_new_entry(&mut r6));
        assert_eq!(r6.tag.as_deref(), Some(CAT_SHOOTER));

        let mut rl = sample("Rocket League", "epic://rl");
        assert!(categorize_new_entry(&mut rl));
        assert_eq!(rl.tag.as_deref(), Some(CAT_COMP));

        let mut manual = sample("Cyberpunk 2077", "steam://rungameid/1091500");
        manual.tag = Some("Favorites".into());
        assert!(!categorize_new_entry(&mut manual));
        assert_eq!(manual.tag.as_deref(), Some("Favorites"));

        let mut launcher = sample("Steam", r"C:\Steam\steam.exe");
        launcher.category = EntryCategory::Launcher;
        assert!(!categorize_new_entry(&mut launcher));
        assert_eq!(launcher.tag, None);
    }
}
