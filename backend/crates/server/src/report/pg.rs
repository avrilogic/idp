//! Remembers how far the answers to reports are read. The inbox belongs to
//! the installation and not to a tenant, and so does this.

use idp_core::kernel::{Result, async_trait};
use idp_core::report;

use crate::db::Db;

pub struct Store(pub Db);

#[async_trait]
impl report::Store for Store {
    async fn read_until(&self) -> Result<i64> {
        let read = sqlx::query_scalar("SELECT answers_read FROM installation");
        Ok(read.fetch_one(self.0.no_tenant()).await?)
    }

    async fn set_read_until(&self, cursor: i64) -> Result<()> {
        sqlx::query("UPDATE installation SET answers_read = $1")
            .bind(cursor)
            .execute(self.0.no_tenant())
            .await?;
        Ok(())
    }
}
