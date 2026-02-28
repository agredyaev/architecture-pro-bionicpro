use crate::error::EtlError;

#[derive(Debug, Clone)]
pub struct Config {
    pub pg_url: String,
    pub ch_url: String,
    pub date: String,
}

impl Config {
    /// Создание конфигурации с валидацией (DI: P-004).
    pub fn new(pg_url: String, ch_url: String, date: String) -> Result<Self, EtlError> {
        validate_date(&date)?;
        Ok(Self {
            pg_url,
            ch_url,
            date,
        })
    }
}

/// Проверка формата даты YYYY-MM-DD (R-006: защита от SQL-инъекции).
pub fn validate_date(date: &str) -> Result<(), EtlError> {
    if date.len() != 10 {
        return Err(EtlError::Config(format!("invalid date length: {date}")));
    }
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() != 3 {
        return Err(EtlError::Config(format!("invalid date format: {date}")));
    }
    for part in &parts {
        if !part.chars().all(|c| c.is_ascii_digit()) {
            return Err(EtlError::Config(format!("non-numeric date component: {date}")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_date_accepted() {
        assert!(validate_date("2026-02-20").is_ok());
    }

    #[test]
    fn injection_rejected() {
        assert!(validate_date("2026-02-20'; DROP TABLE--").is_err());
    }

    #[test]
    fn non_numeric_rejected() {
        assert!(validate_date("abcd-ef-gh").is_err());
    }

    #[test]
    fn config_new_validates_date() {
        let res = Config::new("pg://".into(), "http://ch".into(), "bad".into());
        assert!(res.is_err());
    }
}
