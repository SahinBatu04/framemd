use crate::models::SettingAbMeasurement;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

const EMBEDDED_GAME_SETTINGS_JSON: &str = include_str!("../../../config/game_settings_db.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSettingsDatabase {
    pub schema_version: u32,
    pub games: Vec<GameSettingsProfile>,
    pub universal: GameSettingsProfile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSettingsProfile {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub exe_patterns: Vec<String>,
    #[serde(default)]
    pub title_keywords: Vec<String>,
    pub engine_note_tr: String,
    pub engine_note_en: String,
    pub settings: Vec<GraphicsSettingEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphicsSettingEntry {
    pub id: String,
    pub name_tr: String,
    pub name_en: String,
    pub cpu_impact: String,
    pub gpu_impact: String,
    pub vram_impact: String,
    pub visual_loss: String,
    pub fps_gain_gpu_bound_pct: [u8; 2],
    pub fps_gain_cpu_bound_pct: [u8; 2],
    pub recommended_tr: String,
    pub recommended_en: String,
    pub note_tr: String,
    pub note_en: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnnotatedGraphicsSetting {
    #[serde(flatten)]
    pub entry: GraphicsSettingEntry,
    /// `"high_impact"` | `"vram_priority"` | `"low_effect_wrong_bound"` | `"balanced"`
    pub bottleneck_relevance: String,
    pub bottleneck_advice_tr: Option<String>,
    pub bottleneck_advice_en: Option<String>,
    pub personal_measurement: Option<SettingAbMeasurement>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameSettingsGuideResponse {
    pub profile_id: String,
    pub display_name: String,
    pub is_universal_fallback: bool,
    pub engine_note_tr: String,
    pub engine_note_en: String,
    pub active_bound_type: Option<String>,
    pub active_vram_peak_pct: Option<f64>,
    pub settings: Vec<AnnotatedGraphicsSetting>,
}

/// Loads the embedded 15-game + universal settings database, merging any optional
/// user-edited override file located at `override_path`.
pub fn load_game_settings_db(override_path: Option<&Path>) -> GameSettingsDatabase {
    let mut db: GameSettingsDatabase = serde_json::from_str(EMBEDDED_GAME_SETTINGS_JSON)
        .expect("embedded game_settings_db.json must be valid");

    if let Some(path) = override_path {
        if let Ok(raw) = std::fs::read_to_string(path) {
            if let Ok(extra) = serde_json::from_str::<GameSettingsDatabase>(&raw) {
                for custom_game in extra.games {
                    if let Some(pos) = db.games.iter().position(|g| g.id == custom_game.id) {
                        db.games[pos] = custom_game;
                    } else {
                        db.games.push(custom_game);
                    }
                }
                if !extra.universal.settings.is_empty() {
                    db.universal = extra.universal;
                }
            }
        }
    }

    db
}

/// Resolves the best matching graphics settings guide for a given game, annotates every
/// setting with bottleneck-aware advice, attaches personal A/B measurements, and sorts
/// the highest-impact settings for the user's actual bottleneck to the top.
pub fn resolve_game_settings_guide(
    db: &GameSettingsDatabase,
    exe_name: &str,
    game_title: Option<&str>,
    bound_type: Option<&str>,
    vram_peak_pct: Option<f64>,
    measurements: &[SettingAbMeasurement],
) -> GameSettingsGuideResponse {
    let exe_low = exe_name
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe_name)
        .trim()
        .to_ascii_lowercase();
    let title_low = game_title.unwrap_or("").trim().to_ascii_lowercase();

    // Match order:
    // 1. Specific title match for TFT (since TFT shares League of Legends.exe at runtime)
    // 2. Exact exe_patterns match
    // 3. Title keyword match
    // 4. Universal fallback
    let matched = if title_low.contains("teamfight tactics") || title_low == "tft" {
        db.games.iter().find(|g| g.id == "tft")
    } else {
        None
    }
    .or_else(|| {
        if exe_low.is_empty() {
            None
        } else {
            db.games.iter().find(|g| {
                g.exe_patterns
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&exe_low))
            })
        }
    })
    .or_else(|| {
        if title_low.is_empty() {
            None
        } else {
            db.games.iter().find(|g| {
                g.title_keywords
                    .iter()
                    .any(|kw| title_low.contains(&kw.to_ascii_lowercase()))
            })
        }
    });

    let (profile, is_universal) = match matched {
        Some(p) => (p, false),
        None => (&db.universal, true),
    };

    let meas_map: HashMap<String, SettingAbMeasurement> = measurements
        .iter()
        .map(|m| (m.setting_id.to_ascii_lowercase(), m.clone()))
        .collect();

    let vram_high = vram_peak_pct.map(|v| v >= 85.0).unwrap_or(false);
    let mut annotated: Vec<AnnotatedGraphicsSetting> = profile
        .settings
        .iter()
        .map(|entry| {
            let (rel, adv_tr, adv_en) = classify_relevance(entry, bound_type, vram_high);
            let personal = meas_map.get(&entry.id.to_ascii_lowercase()).cloned();
            AnnotatedGraphicsSetting {
                entry: entry.clone(),
                bottleneck_relevance: rel.to_string(),
                bottleneck_advice_tr: adv_tr,
                bottleneck_advice_en: adv_en,
                personal_measurement: personal,
            }
        })
        .collect();

    annotated.sort_by(|a, b| {
        relevance_rank(&a.bottleneck_relevance)
            .cmp(&relevance_rank(&b.bottleneck_relevance))
            .then_with(|| {
                let gain_a = expected_max_gain(&a.entry, bound_type);
                let gain_b = expected_max_gain(&b.entry, bound_type);
                gain_b.cmp(&gain_a)
            })
    });

    GameSettingsGuideResponse {
        profile_id: profile.id.clone(),
        display_name: if is_universal {
            game_title
                .filter(|t| !t.trim().is_empty())
                .map(|t| t.to_string())
                .unwrap_or_else(|| profile.display_name.clone())
        } else {
            profile.display_name.clone()
        },
        is_universal_fallback: is_universal,
        engine_note_tr: profile.engine_note_tr.clone(),
        engine_note_en: profile.engine_note_en.clone(),
        active_bound_type: bound_type.map(|s| s.to_string()),
        active_vram_peak_pct: vram_peak_pct,
        settings: annotated,
    }
}

fn classify_relevance(
    entry: &GraphicsSettingEntry,
    bound_type: Option<&str>,
    vram_high: bool,
) -> (&'static str, Option<String>, Option<String>) {
    if vram_high && entry.vram_impact == "high" {
        return (
            "vram_priority",
            Some("Son oturumda VRAM sınırdaydı: bu ayarı kısmak ani donmaları öncelikli keser.".to_string()),
            Some("VRAM approached capacity in your last session: lowering this setting prevents streaming freezes first.".to_string()),
        );
    }

    match bound_type {
        Some("cpu_bound") => {
            if entry.cpu_impact == "high" {
                (
                    "high_impact",
                    Some("Son oturumun CPU-sınırlıydı: bu ayar işlemci yükünü doğrudan hafifletir.".to_string()),
                    Some("Your last session was CPU-bound: this setting directly reduces CPU frame time.".to_string()),
                )
            } else if entry.cpu_impact == "low" && entry.gpu_impact == "high" {
                (
                    "low_effect_wrong_bound",
                    Some("Son oturumda GPU değil CPU darboğazındaydın: bunu kısmak FPS'i neredeyse artırmaz.".to_string()),
                    Some("You were CPU-bound, not GPU-bound: lowering this GPU-only setting will barely raise FPS.".to_string()),
                )
            } else {
                ("balanced", None, None)
            }
        }
        Some("gpu_bound") => {
            if entry.gpu_impact == "high" && entry.fps_gain_gpu_bound_pct[1] >= 12 {
                (
                    "high_impact",
                    Some("Son oturumun GPU-sınırlıydı: bu ayar ekran kartında en hızlı FPS artışını verir.".to_string()),
                    Some("Your last session was GPU-bound: this setting delivers the fastest GPU frame-rate boost.".to_string()),
                )
            } else if entry.gpu_impact == "low" && entry.cpu_impact == "high" {
                (
                    "low_effect_wrong_bound",
                    Some("Son oturumda ekran kartı darboğazındaydın: sadece CPU odaklı bu ayar ortalama FPS'i az etkiler.".to_string()),
                    Some("You were GPU-bound: this CPU-focused setting has small impact on average FPS here.".to_string()),
                )
            } else {
                ("balanced", None, None)
            }
        }
        _ => {
            if entry.gpu_impact == "high" || entry.cpu_impact == "high" {
                ("high_impact", None, None)
            } else {
                ("balanced", None, None)
            }
        }
    }
}

fn relevance_rank(rel: &str) -> u8 {
    match rel {
        "vram_priority" => 0,
        "high_impact" => 1,
        "balanced" => 2,
        "low_effect_wrong_bound" => 3,
        _ => 4,
    }
}

fn expected_max_gain(entry: &GraphicsSettingEntry, bound_type: Option<&str>) -> u8 {
    match bound_type {
        Some("cpu_bound") => entry.fps_gain_cpu_bound_pct[1],
        _ => entry.fps_gain_gpu_bound_pct[1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_database_has_15_games_and_12_universal_settings() {
        let db = load_game_settings_db(None);
        assert_eq!(db.games.len(), 15, "must ship 15 curated games");
        assert_eq!(
            db.universal.settings.len(),
            12,
            "universal profile must ship 12 settings"
        );
        for g in &db.games {
            assert!(!g.settings.is_empty(), "{} has empty settings", g.id);
        }
    }

    #[test]
    fn resolves_lol_tft_dying_light_and_universal_with_bottleneck_awareness() {
        let db = load_game_settings_db(None);

        let lol = resolve_game_settings_guide(
            &db,
            "League of Legends.exe",
            Some("League of Legends"),
            Some("cpu_bound"),
            Some(35.0),
            &[],
        );
        assert_eq!(lol.profile_id, "league_of_legends");
        assert!(!lol.is_universal_fallback);
        assert_eq!(
            lol.settings[0].entry.id, "shadows",
            "CPU-bound LoL must rank Shadows #1"
        );
        assert_eq!(lol.settings[0].bottleneck_relevance, "high_impact");

        let tft = resolve_game_settings_guide(
            &db,
            "League of Legends.exe",
            Some("Teamfight Tactics"),
            Some("balanced"),
            Some(40.0),
            &[],
        );
        assert_eq!(tft.profile_id, "tft");

        let dl = resolve_game_settings_guide(
            &db,
            "DyingLightGame_x64_rwdi.exe",
            Some("Dying Light: The Beast"),
            Some("gpu_bound"),
            Some(92.5),
            &[],
        );
        assert_eq!(dl.profile_id, "dying_light");
        assert_eq!(
            dl.settings[0].bottleneck_relevance, "vram_priority",
            "92.5% VRAM must prioritize high-VRAM settings first"
        );

        let unknown = resolve_game_settings_guide(
            &db,
            "MyIndieGame.exe",
            Some("My Indie Game"),
            Some("cpu_bound"),
            Some(50.0),
            &[],
        );
        assert!(unknown.is_universal_fallback);
        assert_eq!(unknown.settings.len(), 12);
        // GPU-only volumetric fog should be flagged as low_effect_wrong_bound when CPU-bound
        let fog = unknown
            .settings
            .iter()
            .find(|s| s.entry.id == "volumetric_fog_clouds")
            .expect("volumetric fog present");
        assert_eq!(fog.bottleneck_relevance, "low_effect_wrong_bound");
    }
}
