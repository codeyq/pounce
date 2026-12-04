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
    /// Parameter (or published parameter) → text with words in braces: "{Name}, {Role}".
    pub fields: BTreeMap<String, String>,
}
