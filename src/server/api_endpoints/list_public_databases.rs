use crate::ayb_db::db_interfaces::AybDb;
use crate::error::AybError;
use crate::http::structs::{PublicDatabase, PublicDatabaseList};
use crate::server::config::AybConfig;
use actix_web::{get, web};

const MAX_PUBLIC_DATABASES: i64 = 10;

/// Lists the most recently created public databases across all entities,
/// newest first. Always empty if the server's operator has turned off
/// `list_public_databases`.
#[get("/v1/public_databases")]
pub async fn list_public_databases(
    ayb_db: web::Data<Box<dyn AybDb>>,
    ayb_config: web::Data<AybConfig>,
) -> Result<web::Json<PublicDatabaseList>, AybError> {
    let databases = if ayb_config.list_public_databases {
        ayb_db
            .list_recent_public_databases(MAX_PUBLIC_DATABASES)
            .await?
            .into_iter()
            .map(PublicDatabase::try_from)
            .collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    Ok(web::Json(PublicDatabaseList { databases }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ayb_db::db_interfaces::connect_to_ayb_db;
    use crate::ayb_db::models::{DBType, Database, Entity, EntityType, PublicSharingLevel};
    use crate::server::config::default_server_config;

    async fn listed_slugs(ayb_db: &(dyn AybDb + 'static), enabled: bool) -> Vec<String> {
        let mut config = default_server_config();
        config.list_public_databases = enabled;
        let app = actix_web::test::init_service(
            actix_web::App::new()
                .app_data(web::Data::new(dyn_clone::clone_box(ayb_db)))
                .app_data(web::Data::new(config))
                .service(super::list_public_databases),
        )
        .await;
        let request = actix_web::test::TestRequest::get()
            .uri("/v1/public_databases")
            .to_request();
        let response: PublicDatabaseList =
            actix_web::test::call_and_read_body_json(&app, request).await;
        response.databases.into_iter().map(|db| db.slug).collect()
    }

    #[actix_web::test]
    async fn lists_newest_public_databases_unless_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}/ayb.sqlite", dir.path().display());
        let ayb_db = connect_to_ayb_db(url).await.unwrap();
        let entity = ayb_db
            .get_or_create_entity(&Entity {
                slug: "owner".to_string(),
                entity_type: EntityType::User as i16,
                display_name: None,
                description: None,
                organization: None,
                location: None,
                links: None,
                created_at: None,
            })
            .await
            .unwrap();
        for i in 0..12 {
            for (name, level) in [
                ("private", PublicSharingLevel::NoAccess),
                ("fork", PublicSharingLevel::Fork),
                ("read-only", PublicSharingLevel::ReadOnly),
            ] {
                ayb_db
                    .create_database(&Database {
                        entity_id: entity.id,
                        slug: format!("{name}-{i}"),
                        db_type: DBType::Sqlite as i16,
                        public_sharing_level: level as i16,
                        created_at: None,
                    })
                    .await
                    .unwrap();
            }
        }

        let expected: Vec<String> = (7..12)
            .rev()
            .flat_map(|i| [format!("read-only-{i}"), format!("fork-{i}")])
            .collect();
        assert_eq!(listed_slugs(&*ayb_db, true).await, expected);
        assert!(listed_slugs(&*ayb_db, false).await.is_empty());
    }
}
