use polars::prelude::*;
use chrono::NaiveDate;
pub fn test_date() {
    let dates = vec![NaiveDate::from_ymd_opt(2023, 1, 1).unwrap()];
    let s = Column::new("dates".into(), &dates);
}
