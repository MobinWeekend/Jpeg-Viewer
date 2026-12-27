//! Undoing hide actions.
use super::*;
use std::fs;
use std::sync::Mutex;

/// Contents of the config file before and after one hide.
pub(super) type Edit = (Vec<u8>, Vec<u8>);

/// Hides that can still be reverted, newest last.
pub(super) static UNDO: Mutex<Vec<Edit>> = Mutex::new(Vec::new());

pub(super) const UNDO_LIMIT: usize = 20;

pub(super) fn push_undo(stack: &mut Vec<Edit>, edit: Edit) {
    // Hiding something that was already hidden changes nothing to revert.
    if edit.0 == edit.1 {
        return;
    }
    if stack.len() == UNDO_LIMIT {
        stack.remove(0);
    }
    stack.push(edit);
}

/// Takes the newest hide, unless the file has been edited since. After an
/// outside edit no older entry is safe to restore, so all are dropped.
pub(super) fn pop_undo(stack: &mut Vec<Edit>, current: &[u8]) -> Result<Edit, String> {
    let edit = stack.pop().ok_or("nothing to undo")?;
    if edit.1 != current {
        stack.clear();
        return Err("visibility.json changed since".into());
    }
    Ok(edit)
}

pub fn can_undo() -> bool {
    !UNDO.lock().unwrap_or_else(|p| p.into_inner()).is_empty()
}

/// Reverts the newest hide. Call again to go further back.
pub fn undo_hide() -> Result<(), String> {
    let file = config_file().ok_or("no config directory")?;
    let current = fs::read(&file).map_err(|e| e.to_string())?;
    let mut stack = UNDO.lock().unwrap_or_else(|p| p.into_inner());
    let edit = pop_undo(&mut stack, &current)?;
    if let Err(error) = save(&file, &edit.0) {
        stack.push(edit);
        return Err(error);
    }
    Ok(())
}
