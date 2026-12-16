use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Container,
    Restart,
    Task(String),
    NewTerminal,
    Refresh,
    Pull,
    Push,
    Float,
    Arrange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot {
    Item(Item),
    Space,
    Flexible,
}

const TASK: &str = "task.";
// A group's id lists its parts' ids, joined by "+", which no item id holds.
pub const GROUP: &str = "group:";

impl Item {
    pub fn id(&self) -> String {
        match self {
            Item::Container => "container".to_string(),
            Item::Restart => "restartContainer".to_string(),
            Item::Task(name) => format!("{TASK}{name}"),
            Item::NewTerminal => "newTerminal".to_string(),
            Item::Refresh => "refresh".to_string(),
            Item::Pull => "pull".to_string(),
            Item::Push => "push".to_string(),
            Item::Float => "float".to_string(),
            Item::Arrange => "arrange".to_string(),
        }
    }

    pub fn from_id(id: &str) -> Option<Item> {
        Some(match id {
            "container" => Item::Container,
            "restartContainer" => Item::Restart,
            "newTerminal" => Item::NewTerminal,
            "refresh" => Item::Refresh,
            "pull" => Item::Pull,
            "push" => Item::Push,
            "float" => Item::Float,
            "arrange" => Item::Arrange,
            _ => Item::Task(id.strip_prefix(TASK)?.to_string()),
        })
    }
}

/// Stop and Restart, a space, the claude task, a flexible space, then Arrange at the right.
pub fn default_layout(claude: Option<&str>) -> Vec<Slot> {
    let mut slots = vec![
        Slot::Item(Item::Container),
        Slot::Item(Item::Restart),
        Slot::Space,
    ];
    if let Some(claude) = claude {
        slots.push(Slot::Item(Item::Task(claude.to_string())));
    }
    slots.extend([Slot::Flexible, Slot::Item(Item::Arrange)]);
    slots
}

/// Every item the Customize panel offers: container items first, then the tasks, then the rest.
pub fn allowed<'a>(tasks: impl IntoIterator<Item = &'a str>) -> Vec<Item> {
    let mut items = vec![Item::Container, Item::Restart];
    items.extend(tasks.into_iter().map(|t| Item::Task(t.to_string())));
    items.extend([
        Item::NewTerminal,
        Item::Refresh,
        Item::Pull,
        Item::Push,
        Item::Float,
        Item::Arrange,
    ]);
    items
}

/// Runs of two or more items with no space between them; each becomes one capsule.
pub fn runs(slots: &[Slot]) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut start = 0;
    for i in 0..=slots.len() {
        if i < slots.len() && matches!(slots[i], Slot::Item(_)) {
            continue;
        }
        if i - start > 1 {
            runs.push(start..i);
        }
        start = i + 1;
    }
    runs
}

pub fn save(slots: &[Slot]) -> String {
    slots
        .iter()
        .map(|slot| match slot {
            Slot::Item(item) => item.id(),
            Slot::Space => "space".to_string(),
            Slot::Flexible => "flexible".to_string(),
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub fn load(text: &str) -> Vec<Slot> {
    text.split(',')
        .filter_map(|id| match id {
            "space" => Some(Slot::Space),
            "flexible" => Some(Slot::Flexible),
            _ => Item::from_id(id).map(Slot::Item),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_stop_restart_space_claude_flexible_space_and_arrange() {
        assert_eq!(
            default_layout(Some("ai")),
            [
                Slot::Item(Item::Container),
                Slot::Item(Item::Restart),
                Slot::Space,
                Slot::Item(Item::Task("ai".to_string())),
                Slot::Flexible,
                Slot::Item(Item::Arrange),
            ]
        );
        assert_eq!(default_layout(None)[3], Slot::Flexible);
    }

    #[test]
    fn ids_round_trip() {
        for item in allowed(["web-1"]) {
            assert_eq!(Item::from_id(&item.id()), Some(item.clone()));
        }
        assert_eq!(Item::Restart.id(), "restartContainer");
        assert_eq!(Item::from_id("nope"), None);
    }

    #[test]
    fn allowed_lists_container_items_tasks_then_the_rest() {
        let ids: Vec<String> = allowed(["server"]).iter().map(Item::id).collect();
        assert_eq!(
            ids,
            [
                "container",
                "restartContainer",
                "task.server",
                "newTerminal",
                "refresh",
                "pull",
                "push",
                "float",
                "arrange"
            ]
        );
    }

    #[test]
    fn items_with_no_space_between_them_share_a_run() {
        assert_eq!(runs(&default_layout(Some("claude"))), vec![0..2]);
        let slots = load("pull,push,refresh,flexible,float,space,container,newTerminal");
        assert_eq!(runs(&slots), [0..3, 6..8]);
        assert!(runs(&[Slot::Item(Item::Float)]).is_empty());
    }

    #[test]
    fn save_and_load_keep_the_layout() {
        let mut slots = default_layout(Some("claude"));
        slots.push(Slot::Item(Item::Task("server".to_string())));
        let text = save(&slots);
        assert_eq!(
            text,
            "container,restartContainer,space,task.claude,flexible,arrange,task.server"
        );
        assert_eq!(load(&text), slots);
        assert_eq!(load("nope,space"), [Slot::Space]);
    }
}
