//! Adapters of the module `report`.

pub mod pg;
pub mod postgate;
pub mod rpc;

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::HeaderMap;
    use axum::routing::post;
    use idp_core::kernel::{Actor, Duration, Result, TenantId, Uuid, async_trait};
    use idp_core::report::{Post, Service};
    use time::format_description::well_known::Rfc3339;

    use super::{pg, postgate};
    use crate::db::testdb;

    #[derive(Default)]
    struct Told(Mutex<Vec<(Actor, i32, String)>>);

    #[async_trait]
    impl Post for Told {
        async fn answer(&self, to: Actor, number: i32, text: &str) -> Result<()> {
            let mut told = self.0.lock().unwrap();
            told.push((to, number, text.to_owned()));
            Ok(())
        }
    }

    /// What the operator writes reaches the one who reported, and once.
    #[tokio::test]
    async fn answers_come_back() {
        let who = Actor {
            tenant: TenantId(Uuid::from_u128(1)),
            id: Uuid::from_u128(2),
        };
        let at = |ago: Duration| (crate::now() - ago).format(&Rfc3339).unwrap();
        let (new, old) = (at(Duration::minutes(1)), at(Duration::days(9)));
        let own = format!("{}/{}", who.tenant.0, who.id);
        let updates = serde_json::json!([
            { "seq": "4", "number": 7, "reporterRef": own, "text": "long ago", "createdAt": old },
            { "seq": "5", "number": 7, "reporterRef": own, "text": " Fixed. ", "createdAt": new },
            { "seq": "6", "number": 7, "reporterRef": own, "createdAt": new },
            { "seq": "9", "number": 8, "reporterRef": "of another program", "text": "x", "createdAt": new },
        ]);
        let answer = async move |headers: HeaderMap, body: String| {
            assert_eq!(headers["authorization"], "Bearer pgk_1");
            let asked: serde_json::Value = serde_json::from_str(&body).unwrap();
            let after: i64 = asked["after"].as_str().unwrap().parse().unwrap();
            let left = updates.as_array().unwrap().iter();
            let left = left.filter(|u| u["seq"].as_str().unwrap().parse::<i64>().unwrap() > after);
            serde_json::json!({ "updates": left.collect::<Vec<_>>() }).to_string()
        };
        let path = "/postgate.v1.ReportService/PullUpdates";
        let door = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", door.local_addr().unwrap());
        let inbox = Router::new().route(path, post(answer));
        tokio::spawn(async move { axum::serve(door, inbox).await });

        testdb::with(async |db| {
            let told = Arc::new(Told::default());
            let service = Service {
                inbox: Some(Arc::new(postgate::Client::new(&url, "pgk_1").unwrap())),
                store: Arc::new(pg::Store(db.clone())),
                post: Some(told.clone()),
                now: crate::now,
                lately: Mutex::default(),
            };
            sqlx::query("INSERT INTO installation (proof) VALUES ('') ON CONFLICT DO NOTHING")
                .execute(db.no_tenant())
                .await
                .unwrap();
            service.deliver().await.unwrap();
            assert_eq!(service.store.read_until().await.unwrap(), 9);
            service.deliver().await.unwrap();
            assert_eq!(*told.0.lock().unwrap(), [(who, 7, "Fixed.".to_owned())]);
        })
        .await;
    }
}
