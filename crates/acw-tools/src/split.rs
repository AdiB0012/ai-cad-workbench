use crate::error::ToolError;
/// The refusal of a change to what `part`, a piece of `whole`, takes from it.
pub(crate) fn change_the_whole(field: &str, part: &str, whole: &str) -> ToolError {
    let mut err = ToolError::invalid(
        field,
        format!(
            "{part} is a piece of {whole} and takes its shape from there: make the change in \
             {whole}, and its pieces get it in the same step"
        ),
    )
    .in_part(part)
    .at_reference(whole);
    err.why = Some(acw_core::Why::PieceOf {
        whole: whole.to_string(),
    });
    err
}
