use serde::{Deserialize, Serialize};

#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YandexProfile {
    pub id: String,
    pub login: String,
    pub display_name: Option<String>,
    pub default_email: Option<String>,
    pub default_avatar_id: Option<String>,
}

impl YandexProfile {
    pub fn avatar_url(&self) -> Option<String> {
        self.default_avatar_id
            .as_ref()
            .map(|id| format!("https://avatars.yandex.net/get-yapic/{}/islands-200", id))
    }
}
