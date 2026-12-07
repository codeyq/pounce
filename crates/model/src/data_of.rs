//! What the fields of a title are filled with (title-data): the row of a table, or what is known of the picture under it. The title keeps the words that it has; when
//! the table is read again (`title op=data_update`) it says what stands there then.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DataOf {
    /// The table; "" = the words of the project, the timeline and the picture under the title.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// The column by which a row is found again; "" = by its number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// What stands in that column, or the number of the row, counted from 1.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub row: String,
    /// The encoding of the table, as the person said it ("gb18030"); "" = it is found.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub encoding: String,
    /// Which of how many it is of those that were made with it, from 1 (`{index}`, `{count}`); 0 = not known (versions before wrote none).
    #[serde(skip_serializing_if = "crate::model::dflt")]
    pub index: u32,
    #[serde(skip_serializing_if = "crate::model::dflt")]
    pub count: u32,
    /// The clip it was made over: what it says is known of that, for as long as it lies over it. 0 = what is seen under it.
    #[serde(skip_serializing_if = "crate::model::dflt")]
    pub over: pn_base::Id,
    /// Parameter (or published parameter) → text with words in braces: "{Name}, {Role}".
    pub fields: BTreeMap<String, String>,
}
