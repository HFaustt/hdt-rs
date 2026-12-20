#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityRef {
    Id(i32),
    GameEntity,
    Name(String),
    Detailed {
        entity_name: String,
        id: i32,
        zone: String,
        zone_pos: i32,
        card_id: String,
        player: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PowerEvent {
    CreateGame,
    GameEntity { entity_id: i32 },
    PlayerEntity {
        entity_id: i32,
        player_id: i32,
        account_hi: u64,
        account_lo: u64,
    },
    FullEntity { entity_id: i32, card_id: String },
    ShowEntity { entity: EntityRef, card_id: String },
    ChangeEntity { entity: EntityRef, card_id: String },
    HideEntity { entity: EntityRef, tag: String, value: String },
    BlockTag { tag: String, value: String },
    TagChange { entity: EntityRef, tag: String, value: String },
    BlockStart { block_type: String, entity: Option<EntityRef> },
    BlockEnd,
    SceneLoaded { prev_mode: String, curr_mode: String },
}

const GAME_STATE_PREFIX: &str = "GameState.DebugPrintPower() - ";
const SCENE_LOADED_PREFIX: &str = "LoadingScreen.OnSceneLoaded() - ";

/// Parses a single line from `LoadingScreen.log`.
pub fn parse_loading_screen_line(line: &str) -> Option<PowerEvent> {
    let idx = line.find(SCENE_LOADED_PREFIX)?;
    let rest = line[idx + SCENE_LOADED_PREFIX.len()..].trim();
    if !rest.starts_with("prevMode=") {
        return None;
    }
    let prev_mode = extract_kv(rest, "prevMode=")?.to_string();
    let curr_mode = extract_kv(rest, "currMode=")?.to_string();
    Some(PowerEvent::SceneLoaded {
        prev_mode,
        curr_mode,
    })
}

/// Parses a single line from `Power.log`.
/// Strictly parses `GameState.DebugPrintPower() - ` lines to avoid duplicating
/// events from Hearthstone's animation queue (`PowerTaskList.DebugPrintPower()`).
pub fn parse_power_line(line: &str) -> Option<PowerEvent> {
    let idx = line.find(GAME_STATE_PREFIX)?;
    let rest = line[idx + GAME_STATE_PREFIX.len()..].trim_end();
    let trimmed = rest.trim_start();
    if trimmed.is_empty() {
        return None;
    }

    if trimmed == "CREATE_GAME" {
        return Some(PowerEvent::CreateGame);
    }

    if let Some(after) = trimmed.strip_prefix("tag=") {
        let (tag, value) = split_tag_value(after)?;
        return Some(PowerEvent::BlockTag {
            tag: tag.to_string(),
            value: value.to_string(),
        });
    }

    if let Some(after) = trimmed.strip_prefix("TAG_CHANGE Entity=") {
        let (entity_str, tag_part) = split_before_tag(after)?;
        let (tag, value) = split_tag_value(tag_part)?;
        return Some(PowerEvent::TagChange {
            entity: parse_entity_ref(entity_str),
            tag: tag.to_string(),
            value: value.to_string(),
        });
    }

    if let Some(after) = trimmed.strip_prefix("FULL_ENTITY - Creating ") {
        let id = extract_kv(after, "ID=")?.parse::<i32>().ok()?;
        let card_id = extract_kv(after, "CardID=").unwrap_or("").to_string();
        return Some(PowerEvent::FullEntity { entity_id: id, card_id });
    }

    if let Some(after) = trimmed.strip_prefix("SHOW_ENTITY - Updating Entity=") {
        let card_marker = " CardID=";
        let pos = after.rfind(card_marker)?;
        let entity_str = &after[..pos];
        let card_id = after[pos + card_marker.len()..].trim().to_string();
        return Some(PowerEvent::ShowEntity {
            entity: parse_entity_ref(entity_str),
            card_id,
        });
    }

    if let Some(after) = trimmed.strip_prefix("CHANGE_ENTITY - Updating Entity=") {
        let card_marker = " CardID=";
        let pos = after.rfind(card_marker)?;
        let entity_str = &after[..pos];
        let card_id = after[pos + card_marker.len()..].trim().to_string();
        return Some(PowerEvent::ChangeEntity {
            entity: parse_entity_ref(entity_str),
            card_id,
        });
    }

    if let Some(after) = trimmed.strip_prefix("HIDE_ENTITY - Entity=") {
        let (entity_str, tag_part) = split_before_tag(after)?;
        let (tag, value) = split_tag_value(tag_part)?;
        return Some(PowerEvent::HideEntity {
            entity: parse_entity_ref(entity_str),
            tag: tag.to_string(),
            value: value.to_string(),
        });
    }

    if let Some(after) = trimmed.strip_prefix("GameEntity EntityID=") {
        let id = after
            .split_whitespace()
            .next()?
            .parse::<i32>()
            .ok()?;
        return Some(PowerEvent::GameEntity { entity_id: id });
    }

    if let Some(after) = trimmed.strip_prefix("Player EntityID=") {
        let entity_id = after.split_whitespace().next()?.parse::<i32>().ok()?;
        let player_id = extract_kv(after, "PlayerID=")?.parse::<i32>().ok()?;
        let account_hi = extract_kv(after, "hi=")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let account_lo = extract_kv(after, "lo=")
            .and_then(|s| s.trim_end_matches(']').parse::<u64>().ok())
            .unwrap_or(0);
        return Some(PowerEvent::PlayerEntity {
            entity_id,
            player_id,
            account_hi,
            account_lo,
        });
    }

    if let Some(after) = trimmed.strip_prefix("BLOCK_START BlockType=") {
        let block_type = after.split_whitespace().next().unwrap_or("").to_string();
        let entity = if let Some(pos) = after.find("Entity=") {
            let e_part = &after[pos + "Entity=".len()..];
            let end = find_block_entity_end(e_part);
            Some(parse_entity_ref(e_part[..end].trim()))
        } else {
            None
        };
        return Some(PowerEvent::BlockStart { block_type, entity });
    }

    if trimmed == "BLOCK_END" {
        return Some(PowerEvent::BlockEnd);
    }

    None
}

fn find_block_entity_end(s: &str) -> usize {
    let mut end = s.len();
    for marker in [
        " EffectCardId=",
        " EffectIndex=",
        " Target=",
        " SubOption=",
        " TriggerKeyword=",
    ] {
        if let Some(idx) = s.find(marker) {
            if idx < end {
                end = idx;
            }
        }
    }
    end
}

fn split_before_tag(s: &str) -> Option<(&str, &str)> {
    let idx = s.rfind(" tag=")?;
    Some((&s[..idx], &s[idx + 5..]))
}

fn split_tag_value(s: &str) -> Option<(&str, &str)> {
    let idx = s.find(" value=")?;
    let tag = s[..idx].trim();
    let val = s[idx + 7..].trim();
    Some((tag, val))
}

fn extract_kv<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let trimmed_key = key.trim_start();
    let mut offset = 0;
    while let Some(rel) = s[offset..].find(trimmed_key) {
        let idx = offset + rel;
        let valid_boundary = idx == 0
            || s.as_bytes()[idx - 1].is_ascii_whitespace()
            || s.as_bytes()[idx - 1] == b'[';
        if valid_boundary {
            let after = &s[idx + trimmed_key.len()..];
            let end = after
                .find(|c: char| c.is_whitespace() || c == ']')
                .unwrap_or(after.len());
            return Some(&after[..end]);
        }
        offset = idx + trimmed_key.len();
    }
    None
}

pub fn parse_entity_ref(raw: &str) -> EntityRef {
    let s = raw.trim();
    if s == "GameEntity" {
        return EntityRef::GameEntity;
    }
    if let Ok(id) = s.parse::<i32>() {
        return EntityRef::Id(id);
    }
    if s.starts_with('[') && s.ends_with(']') {
        let inner = &s[1..s.len() - 1];
        if let Some(id) = extract_kv(inner, " id=").and_then(|v| v.parse::<i32>().ok()) {
            let entity_name = inner
                .strip_prefix("entityName=")
                .and_then(|r| r.find(" id=").map(|i| r[..i].to_string()))
                .unwrap_or_default();
            let zone = extract_kv(inner, " zone=").unwrap_or("").to_string();
            let zone_pos = extract_kv(inner, " zonePos=")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            let card_id = extract_kv(inner, " cardId=").unwrap_or("").to_string();
            let player = extract_kv(inner, " player=")
                .and_then(|v| v.parse::<i32>().ok())
                .unwrap_or(0);
            return EntityRef::Detailed {
                entity_name,
                id,
                zone,
                zone_pos,
                card_id,
                player,
            };
        }
    }
    EntityRef::Name(s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_power_lines_and_ignores_task_list() {
        let tl = "D 17:14:08.5177331 PowerTaskList.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=TURN value=2";
        assert!(parse_power_line(tl).is_none());

        let gs = "D 17:14:08.4510941 GameState.DebugPrintPower() -     TAG_CHANGE Entity=GameEntity tag=BOARD_VISUAL_STATE value=2 ";
        assert_eq!(
            parse_power_line(gs),
            Some(PowerEvent::TagChange {
                entity: EntityRef::GameEntity,
                tag: "BOARD_VISUAL_STATE".into(),
                value: "2".into()
            })
        );

        let detailed = "D 17:13:21.1204807 GameState.DebugPrintPower() - TAG_CHANGE Entity=[entityName=Kerrigan, Queen of Blades id=175 zone=SETASIDE zonePos=0 cardId=BG31_HERO_811 player=14] tag=PLAYER_LEADERBOARD_PLACE value=2 ";
        match parse_power_line(detailed) {
            Some(PowerEvent::TagChange {
                entity:
                    EntityRef::Detailed {
                        entity_name,
                        id,
                        card_id,
                        player,
                        ..
                    },
                tag,
                value,
            }) => {
                assert_eq!(entity_name, "Kerrigan, Queen of Blades");
                assert_eq!(id, 175);
                assert_eq!(card_id, "BG31_HERO_811");
                assert_eq!(player, 14);
                assert_eq!(tag, "PLAYER_LEADERBOARD_PLACE");
                assert_eq!(value, "2");
            }
            other => panic!("unexpected parse result: {other:?}"),
        }
    }
}
