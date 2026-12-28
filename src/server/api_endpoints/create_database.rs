use crate::ayb_db::db_interfaces::AybDb;
use crate::ayb_db::models::{DBType, Database, InstantiatedEntity, PublicSharingLevel};
use std::str::FromStr;

use crate::error::AybError;

use crate::hosted_db::daemon_registry::DaemonRegistry;
use crate::hosted_db::paths::{
    instantiated_new_database_path, pathbuf_to_parent, set_current_database_and_clean_up,
};
use crate::http::structs::{Database as APIDatabase, EntityDatabasePath};
use crate::server::config::AybConfig;
use crate::server::permissions::can_create_database;
use crate::server::utils::{get_required_header, unwrap_authenticated_entity};
use crate::server::validation::validate_database_slug;
use actix_web::{post, web, HttpRequest, HttpResponse};

#[post(
    "/{entity}/{database}/create",
    wrap = "actix_web_httpauth::middleware::HttpAuthentication::bearer(crate::server::server_runner::entity_validator)"
)]
async fn create_database(
    path: web::Path<EntityDatabasePath>,
    req: HttpRequest,
    ayb_db: web::Data<Box<dyn AybDb>>,
    ayb_config: web::Data<AybConfig>,
    daemon_registry: web::Data<DaemonRegistry>,
    authenticated_entity: Option<web::ReqData<InstantiatedEntity>>,
) -> Result<HttpResponse, AybError> {
    let entity_slug = &path.entity;
    validate_database_slug(&path.database)?;

    let entity = ayb_db.get_entity_by_slug(entity_slug).await?;
    let db_type = DBType::from_str(&get_required_header(&req, "db-type")?)?;
    let public_sharing_level = get_required_header(&req, "public-sharing-level")?;
    let database = Database {
        entity_id: entity.id,
        slug: path.database.clone(),
        db_type: db_type as i16,
        public_sharing_level: PublicSharingLevel::from_str(&public_sharing_level)? as i16,
        created_at: Some(chrono::Utc::now().naive_utc()),
    };
    let authenticated_entity = unwrap_authenticated_entity(&authenticated_entity)?;
    if can_create_database(&authenticated_entity, &entity) {
        let created_database = ayb_db.create_database(&database).await?;
        let db_path =
            instantiated_new_database_path(entity_slug, &path.database, &ayb_config.data_path)?;
        set_current_database_and_clean_up(&pathbuf_to_parent(&db_path)?, &daemon_registry).await?;
        Ok(HttpResponse::Created().json(APIDatabase::from_persisted(&entity, &created_database)))
    } else {
        Err(AybError::Other {
            message: format!(
                "Authenticated entity {} can't create a database for entity {}",
                authenticated_entity.slug, entity_slug
            ),
        })
    }
}
