use diesel::prelude::*;
use domain::ports::repositories::AppSettingRepository;
use shared::{errors::Error, types::SoundomeResult};

use crate::schema::app_setting;

pub struct DieselAppSettingRepository;

impl DieselAppSettingRepository {
    pub fn new() -> Self {
        Self
    }
}

impl Default for DieselAppSettingRepository {
    fn default() -> Self {
        Self::new()
    }
}

impl AppSettingRepository for DieselAppSettingRepository {
    fn get(&self, conn: &mut SqliteConnection, key: &str) -> SoundomeResult<Option<String>> {
        app_setting::table
            .filter(app_setting::key.eq(key))
            .select(app_setting::value)
            .first::<String>(conn)
            .optional()
            .map_err(|e| Error::Database(format!("Failed to read app_setting '{key}': {e}")))
    }

    fn set(&self, conn: &mut SqliteConnection, key: &str, value: &str) -> SoundomeResult<()> {
        diesel::insert_into(app_setting::table)
            .values((app_setting::key.eq(key), app_setting::value.eq(value)))
            .on_conflict(app_setting::key)
            .do_update()
            .set((
                app_setting::value.eq(value),
                app_setting::updated_at.eq(diesel::dsl::sql::<diesel::sql_types::Timestamp>(
                    "CURRENT_TIMESTAMP",
                )),
            ))
            .execute(conn)
            .map(|_| ())
            .map_err(|e| Error::Database(format!("Failed to write app_setting '{key}': {e}")))
    }

    fn list_all(&self, conn: &mut SqliteConnection) -> SoundomeResult<Vec<(String, String)>> {
        app_setting::table
            .select((app_setting::key, app_setting::value))
            .order(app_setting::key.asc())
            .load::<(String, String)>(conn)
            .map_err(|e| Error::Database(format!("Failed to list app_setting: {e}")))
    }

    fn delete(&self, conn: &mut SqliteConnection, key: &str) -> SoundomeResult<()> {
        diesel::delete(app_setting::table.filter(app_setting::key.eq(key)))
            .execute(conn)
            .map(|_| ())
            .map_err(|e| Error::Database(format!("Failed to delete app_setting '{key}': {e}")))
    }
}
