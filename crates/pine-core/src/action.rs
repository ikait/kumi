use serde::{Deserialize, Serialize};

use crate::error::{PineCoreError, Result};
use crate::source::{SectionId, SourceRange};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActionId(pub u64);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Action {
    Link {
        id: ActionId,
        section_id: SectionId,
        source: SourceRange,
        target: String,
    },
    Note {
        id: ActionId,
        section_id: SectionId,
        source: SourceRange,
        note_id: String,
    },
}

impl Action {
    pub fn id(&self) -> ActionId {
        match self {
            Self::Link { id, .. } | Self::Note { id, .. } => *id,
        }
    }
}

#[derive(Debug)]
pub(crate) struct ActionTableBuilder {
    actions: Vec<Action>,
    next_id: Option<u64>,
}

impl ActionTableBuilder {
    pub(crate) fn new() -> Self {
        Self {
            actions: Vec::new(),
            next_id: Some(1),
        }
    }

    fn take_id(&mut self) -> Result<ActionId> {
        let raw = self
            .next_id
            .ok_or(PineCoreError::Layout("action id exhausted"))?;
        self.next_id = raw.checked_add(1);
        Ok(ActionId(raw))
    }

    pub(crate) fn add_link(
        &mut self,
        section_id: SectionId,
        source: SourceRange,
        target: String,
    ) -> Result<ActionId> {
        let id = self.take_id()?;
        self.actions.push(Action::Link {
            id,
            section_id,
            source,
            target,
        });
        Ok(id)
    }

    pub(crate) fn add_note(
        &mut self,
        section_id: SectionId,
        source: SourceRange,
        note_id: String,
    ) -> Result<ActionId> {
        let id = self.take_id()?;
        self.actions.push(Action::Note {
            id,
            section_id,
            source,
            note_id,
        });
        Ok(id)
    }

    pub(crate) fn finish(self) -> Vec<Action> {
        self.actions
    }

    #[cfg(test)]
    fn starting_at(next_id: u64) -> Self {
        Self {
            actions: Vec::new(),
            next_id: Some(next_id),
        }
    }
}

impl Default for ActionTableBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn action_id_allocator_allows_max_once_then_reports_exhaustion() {
        let mut actions = ActionTableBuilder::starting_at(u64::MAX);

        let first = actions
            .add_link(SectionId(1), SourceRange::new(0, 1), "target".to_string())
            .unwrap();
        let second = actions.add_note(SectionId(1), SourceRange::new(1, 2), "note".to_string());

        assert_eq!(first, ActionId(u64::MAX));
        assert_eq!(second, Err(PineCoreError::Layout("action id exhausted")));
        let actions = actions.finish();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].id(), ActionId(u64::MAX));
        assert_ne!(actions[0].id(), ActionId(0));
    }
}
