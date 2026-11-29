/// The layout of the records the crate reads: the kinds there are, the parts of each key and the fields of each value. A change to the layout raises it. [`crate::Data::from_static`] refuses data written under another schema.
pub const SCHEMA: u32 = 1;
