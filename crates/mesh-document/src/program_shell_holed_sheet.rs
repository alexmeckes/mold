//! Selection cardinality for opt-in logical-hole shells; controls reuse ShellFinish.
use crate::{
    EntityKind, Result,
    program::{Edit, Target, failure},
};
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    if matches!(edit, Edit::ShellHoledSheet { .. })
        && (primary.entity_kind != EntityKind::Face
            || primary.min_count < 1
            || primary.max_count > 8192
            || primary.min_count > primary.max_count)
    {
        return Err(failure(
            None,
            "shell_holed_sheet requires count-checked 1..8192 faces forming complete open sheet components",
        ));
    }
    Ok(vec![])
}
