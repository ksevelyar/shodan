use std::{
    fs::{self, OpenOptions},
    path::Path,
    sync::atomic::AtomicBool,
};

use serde::Deserialize;

use super::{replace_file_atomically, resolve_path, run_file_mutation};

pub(super) fn describe() -> serde_json::Value {
    serde_json::json!({"type":"function","function":{"name":"edit","description":"Edit one file using exact, unique, non-overlapping replacements against the original. Include all changes to the file in one call. Prefer over bash for edits.","parameters":{"type":"object","properties":{"path":{"type":"string","description":"File path"},"edits":{"type":"array","minItems":1,"items":{"type":"object","properties":{"oldText":{"type":"string","description":"Nonempty text to replace, unique in the original file"},"newText":{"type":"string","description":"Replacement text"}},"required":["oldText","newText"]}}},"required":["path","edits"]}}})
}

#[derive(Deserialize)]
pub(super) struct EditArguments {
    pub path: String,
    pub edits: Vec<Replacement>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Replacement {
    old_text: String,
    new_text: String,
}

pub(super) async fn edit_file(
    arguments: EditArguments,
    working_directory: std::path::PathBuf,
) -> Result<(String, String, String), String> {
    run_file_mutation(move |cancelled| apply_edits(arguments, &working_directory, cancelled)).await
}

fn apply_edits(
    arguments: EditArguments,
    working_directory: &Path,
    cancelled: &AtomicBool,
) -> Result<(String, String, String), String> {
    if arguments.edits.is_empty() {
        return Err("edits must contain at least one replacement".to_owned());
    }
    let path = fs::canonicalize(resolve_path(working_directory, Path::new(&arguments.path))?)
        .map_err(|error| format!("Could not edit {}: {error}", arguments.path))?;
    let metadata = fs::metadata(&path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err(format!("{} is not a file", arguments.path));
    }
    let original = fs::read_to_string(&path)
        .map_err(|error| format!("Could not read {}: {error}", arguments.path))?;
    let mut regions = Vec::new();
    for (index, replacement) in arguments.edits.iter().enumerate() {
        if replacement.old_text.is_empty() {
            return Err(format!("edits[{index}].oldText must not be empty."));
        }
        let mut matches = original.char_indices().filter_map(|(position, _)| {
            original[position..]
                .starts_with(&replacement.old_text)
                .then_some(position)
        });
        let start = matches.next().ok_or_else(|| {
            format!(
                "Could not find edits[{index}] in {}. Each replacement must match exactly.",
                arguments.path
            )
        })?;
        let occurrences = 1 + matches.count();
        if occurrences > 1 {
            return Err(format!(
                "Found {occurrences} occurrences of edits[{index}] in {}. Each replacement must match a unique region.",
                arguments.path
            ));
        }
        regions.push((
            start,
            start + replacement.old_text.len(),
            index,
            &replacement.new_text,
        ));
    }
    regions.sort_by_key(|region| region.0);
    for overlapping_regions in regions.windows(2) {
        let [first, second] = overlapping_regions else {
            unreachable!("region windows contain two elements");
        };
        if first.1 > second.0 {
            return Err(format!(
                "edits[{}] and edits[{}] overlap in {}. Merge them into one edit or target disjoint regions.",
                first.2, second.2, arguments.path
            ));
        }
    }
    let mut updated = String::new();
    let mut position = 0;
    for (start, end, _, replacement) in regions {
        updated.push_str(&original[position..start]);
        updated.push_str(replacement);
        position = end;
    }
    updated.push_str(&original[position..]);
    if original == updated {
        return Err(format!(
            "No changes made to {}. The replacements produced identical content.",
            arguments.path
        ));
    }
    OpenOptions::new()
        .write(true)
        .open(&path)
        .map_err(|error| format!("Could not write {}: {error}", arguments.path))?;
    replace_file_atomically(&path, &updated, Some(&metadata), cancelled)
        .map_err(|error| format!("Could not write {}: {error}", arguments.path))?;
    Ok((arguments.path, original, updated))
}
