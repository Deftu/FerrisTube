mod label;
mod page;
mod row_text;
mod text;

pub use label::{label, menu_label};
pub use page::page_of;
pub use row_text::{Kind, RowText, finished_at};
pub use text::{UNTITLED, length, megabytes, saved_facts, title};
