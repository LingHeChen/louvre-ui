//! Platform-independent semantics and keyboard activation.
use crate::{Event, Node};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role {
    Group,
    Label,
    Image,
    Button,
    CheckBox,
    Switch,
    Tab,
    TextInput,
    MultilineTextInput,
    Slider,
    Progress,
    Table,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Action {
    Focus,
    Press,
    Increment,
    Decrement,
    SetValue,
    SelectRow,
}

#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Semantics {
    pub role: Role,
    pub label: String,
    pub value: Option<String>,
    pub checked: Option<bool>,
    pub disabled: bool,
    pub actions: Vec<Action>,
}

impl Node {
    pub fn semantics(&self) -> Semantics {
        let role = match self.kind.as_str() {
            "Text" => Role::Label,
            "Image" | "Canvas" => Role::Image,
            "Button" => Role::Button,
            "Checkbox" => Role::CheckBox,
            "Toggle" => Role::Switch,
            "Tab" => Role::Tab,
            "Input" if self.multiline => Role::MultilineTextInput,
            "Input" => Role::TextInput,
            "Slider" => Role::Slider,
            "Progress" => Role::Progress,
            "Table" => Role::Table,
            "VirtualList" => Role::List,
            _ => Role::Group,
        };
        let mut actions = Vec::new();
        if self.focusable() {
            actions.push(Action::Focus);
            if self.is_button() {
                actions.push(Action::Press);
            }
            if role == Role::Slider {
                actions.extend([Action::Increment, Action::Decrement, Action::SetValue]);
            }
            if self.kind == "Input" {
                actions.push(Action::SetValue);
            }
            if self.grid.is_some() {
                actions.push(Action::SelectRow);
            }
        }
        let label = if !self.label.is_empty() {
            self.label.clone()
        } else if self.kind == "Input" {
            self.placeholder.clone()
        } else if self.is_button() && self.text.is_empty() {
            self.children
                .iter()
                .map(|child| child.semantics().label)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            self.text.clone()
        };
        let value = match role {
            Role::TextInput | Role::MultilineTextInput => Some(self.text.clone()),
            Role::Progress | Role::Slider => Some(self.value.to_string()),
            Role::List | Role::Table => self.grid.as_ref().map(|g| g.source.len().to_string()),
            _ => None,
        };
        let checked =
            matches!(role, Role::CheckBox | Role::Switch | Role::Tab).then_some(self.checked);
        Semantics {
            role,
            label,
            value,
            disabled: self.disabled,
            checked,
            actions,
        }
    }

    pub fn key_event(&self, key: &str) -> Option<Event> {
        if !self.focusable() {
            return None;
        }
        if self.is_button() && matches!(key, "enter" | "space") {
            return Some(Event::Press);
        }
        if self.kind == "Input" && !self.multiline && key == "enter" {
            return Some(Event::Submit);
        }
        if self.kind == "Slider" {
            let step = (self.max - self.min) / 100.;
            let value = match key {
                "left" | "down" => self.value - step,
                "right" | "up" => self.value + step,
                "home" => self.min,
                "end" => self.max,
                _ => return None,
            };
            return Some(Event::Value(value.clamp(self.min, self.max)));
        }
        if let Some(grid) = &self.grid {
            let last = grid.source.len().checked_sub(1)?;
            let index = match key {
                "up" => grid.selected.map_or(last, |i| i.saturating_sub(1)),
                "down" => grid.selected.map_or(0, |i| (i + 1).min(last)),
                "home" => 0,
                "end" => last,
                "enter" | "space" => grid.selected?,
                _ => return None,
            };
            return Some(Event::Row {
                index,
                key: grid.source.get(index)?.key,
            });
        }
        None
    }
}
