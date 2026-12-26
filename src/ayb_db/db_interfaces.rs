use crate::ayb_db::models::{
    APIToken, APITokenWithDatabase, AuthenticationMethod, Database, DatabasePermission,
    DatabaseWithEntity, Entity, EntityDatabasePermission, EntityDatabaseSharingLevel,
    InstantiatedAuthenticationMethod, InstantiatedDatabase, InstantiatedEntity,
    NewOAuthAuthorizationRequest, OAuthAuthorizationRequest, OAuthAuthorizationRequestWithDatabase,
    PartialDatabase, PartialEntity, PublicSharingLevel,
};
use crate::error::AybError;
use async_trait::async_trait;
use dyn_clone::{clone_trait_object, DynClone};
use sqlx::{
    migrate,
    postgres::PgPoolOptions,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
    Pool, Postgres, QueryBuilder, Sqlite,
};
use std::str::FromStr;

// AybDb is a trait for a database interface for storing `ayb`'s
// metadata. To support different databases (e.g., SQLite and
// Postgres) via `sqlx`, which requires static types for connection
// pools and query execution, the AybDb trait is implemented for each
// database, with shared code provided by the `implement_ayb_db`
// macro. This is inspired by the `seafowl` project's implementation,
// the details of which can be found here:
// https://github.com/splitgraph/seafowl/blob/542159ebb42cada59cea6bd82fef4ab9e9724a94/src/repository/default.rs#L28
#[async_trait]
pub trait AybDb: DynClone + Send + Sync {
    fn is_duplicate_constraint_error(&self, db_error: &dyn sqlx::error::DatabaseError) -> bool;
    async fn create_api_token(&self, api_token: &APIToken) -> Result<APIToken, AybError>;
    async fn create_authentication_method(
        &self,
        method: &AuthenticationMethod,
    ) -> Result<InstantiatedAuthenticationMethod, AybError>;
    async fn create_database(&self, database: &Database) -> Result<InstantiatedDatabase, AybError>;
    async fn delete_entity_database_permission(
        &self,
        entity_id: i32,
        database_id: i32,
    ) -> Result<(), AybError>;
    async fn get_or_create_entity(&self, entity: &Entity) -> Result<InstantiatedEntity, AybError>;
    async fn get_api_token(&self, short_token: &str) -> Result<APIToken, AybError>;
    async fn get_database(
        &self,
        entity_slug: &str,
        database_slug: &str,
    ) -> Result<InstantiatedDatabase, AybError>;
    async fn get_entity_by_slug(&self, entity_slug: &str) -> Result<InstantiatedEntity, AybError>;
    async fn get_entity_by_id(&self, entity_id: i32) -> Result<InstantiatedEntity, AybError>;
    async fn get_entity_database_permission(
        &self,
        entity: &InstantiatedEntity,
        database: &InstantiatedDatabase,
    ) -> Result<Option<EntityDatabasePermission>, AybError>;
    async fn update_database_by_id(
        &self,
        database_id: i32,
        database: &PartialDatabase,
    ) -> Result<InstantiatedDatabase, AybError>;
    async fn update_entity_by_id(
        &self,
        entity_id: i32,
        entity: &PartialEntity,
    ) -> Result<InstantiatedEntity, AybError>;
    async fn update_or_create_entity_database_permission(
        &self,
        permission: &EntityDatabasePermission,
    ) -> Result<(), AybError>;
    async fn list_authentication_methods(
        &self,
        entity: &InstantiatedEntity,
    ) -> Result<Vec<InstantiatedAuthenticationMethod>, AybError>;
    async fn list_databases_by_entity(
        &self,
        entity: &InstantiatedEntity,
    ) -> Result<Vec<InstantiatedDatabase>, AybError>;
    async fn list_recent_public_databases(
        &self,
        limit: i64,
    ) -> Result<Vec<DatabaseWithEntity>, AybError>;
    async fn list_database_permissions(
        &self,
        database: &InstantiatedDatabase,
    ) -> Result<Vec<DatabasePermission>, AybError>;
    async fn list_api_tokens(
        &self,
        entity: &InstantiatedEntity,
    ) -> Result<Vec<APITokenWithDatabase>, AybError>;
    async fn revoke_api_token(
        &self,
        entity: &InstantiatedEntity,
        short_token: &str,
    ) -> Result<(), AybError>;
    async fn create_oauth_authorization_request(
        &self,
        request: &NewOAuthAuthorizationRequest,
    ) -> Result<OAuthAuthorizationRequest, AybError>;
    async fn get_oauth_authorization_request(
        &self,
        code: &str,
    ) -> Result<OAuthAuthorizationRequestWithDatabase, AybError>;
    async fn mark_oauth_authorization_request_used(&self, code: &str) -> Result<(), AybError>;
}

clone_trait_object!(AybDb);

#[macro_export]
macro_rules! implement_ayb_db {
    ($db_type: ident) => {
        #[async_trait]
        impl AybDb for $db_type {
            fn is_duplicate_constraint_error(
                &self,
                db_error: &dyn sqlx::error::DatabaseError,
            ) -> bool {
                match db_error.code() {
                    Some(code) => code == $db_type::DUPLICATE_CONSTRAINT_ERROR_CODE,
                    None => false,
                }
            }

            async fn create_api_token(&self, api_token: &APIToken) -> Result<APIToken, AybError> {
                let returned_token: APIToken = sqlx::query_as(
                    r#"
                INSERT INTO api_token ( entity_id, short_token, hash, database_id, query_permission_level, app_name, created_at, expires_at, revoked_at )
                VALUES ( $1, $2, $3, $4, $5, $6, $7, $8, $9 )
RETURNING entity_id, short_token, hash, database_id, query_permission_level, app_name, created_at, expires_at, revoked_at
                "#,
                )
                    .bind(api_token.entity_id)
                    .bind(&api_token.short_token)
                    .bind(&api_token.hash)
                    .bind(api_token.database_id)
                    .bind(api_token.query_permission_level)
                    .bind(&api_token.app_name)
                    .bind(api_token.created_at)
                    .bind(api_token.expires_at)
                    .bind(api_token.revoked_at)
                    .fetch_one(&self.pool)
                    .await?;

                Ok(returned_token)
            }

            async fn create_authentication_method(
                &self,
                method: &AuthenticationMethod,
            ) -> Result<InstantiatedAuthenticationMethod, AybError> {
                let instantiated_method: InstantiatedAuthenticationMethod = sqlx::query_as(
                    r#"
                INSERT INTO authentication_method ( entity_id, method_type, status, email_address )
                VALUES ( $1, $2, $3, $4 )
                RETURNING id, entity_id, method_type, status, email_address
                "#,
                )
                .bind(method.entity_id)
                .bind(method.method_type)
                .bind(method.status)
                .bind(&method.email_address)
                .fetch_one(&self.pool)
                .await?;

                Ok(instantiated_method)
            }

            async fn create_database(
                &self,
                database: &Database,
            ) -> Result<InstantiatedDatabase, AybError> {
                let db: InstantiatedDatabase = sqlx::query_as(
                    r#"
                INSERT INTO database ( entity_id, slug, db_type, public_sharing_level, created_at )
                VALUES ( $1, $2, $3, $4, $5 )
                RETURNING id, entity_id, slug, db_type, public_sharing_level, created_at
                "#,
                )
                .bind(database.entity_id)
                .bind(&database.slug)
                .bind(database.db_type)
                .bind(database.public_sharing_level)
                .bind(database.created_at)
                .fetch_one(&self.pool)
                .await
                .or_else(|err| match err {
                    sqlx::Error::Database(db_error)
                        if self.is_duplicate_constraint_error(&*db_error) =>
                    {
                        Err(AybError::Other {
                            message: format!("Database already exists"),
                        })
                    }
                    _ => Err(AybError::from(err)),
                })?;

                Ok(db)
            }

            async fn delete_entity_database_permission(
                &self,
                entity_id: i32,
                database_id: i32,
            ) -> Result<(), AybError> {
                sqlx::query(
                    r#"
DELETE FROM entity_database_permission
WHERE entity_id = $1 AND database_id = $2;
            "#,
                )
                    .bind(entity_id)
                    .bind(database_id)
                    .execute(&self.pool)
                    .await?;
                Ok(())
            }


            async fn get_api_token(
                &self,
                short_token: &str,
            ) -> Result<APIToken, AybError> {
                let api_token: APIToken = sqlx::query_as(
                    r#"
SELECT
    short_token,
    entity_id,
    hash,
    database_id,
    query_permission_level,
    app_name,
    created_at,
    expires_at,
    revoked_at
FROM api_token
WHERE short_token = $1
        "#,
                )
                .bind(short_token)
                .fetch_one(&self.pool)
                .await
                .or_else(|err| match err {
                    sqlx::Error::RowNotFound => Err(AybError::RecordNotFound {
                        id: short_token.into(),
                        record_type: "api_token".into(),
                    }),
                    _ => Err(AybError::from(err)),
                })?;

                Ok(api_token)
            }

            async fn get_database(
                &self,
                entity_slug: &str,
                database_slug: &str,
            ) -> Result<InstantiatedDatabase, AybError> {
                let db: InstantiatedDatabase = sqlx::query_as(
                    r#"
SELECT
    database.id,
    database.slug,
    database.entity_id,
    database.db_type,
    database.public_sharing_level,
    database.created_at
FROM database
JOIN entity on database.entity_id = entity.id
WHERE
    entity.slug = $1
    AND database.slug = $2
        "#,
                )
                .bind(entity_slug)
                .bind(database_slug)
                .fetch_one(&self.pool)
                .await
                .or_else(|err| match err {
                    sqlx::Error::RowNotFound => Err(AybError::RecordNotFound {
                        id: format!("{}/{}", entity_slug, database_slug),
                        record_type: "database".into(),
                    }),
                    _ => Err(AybError::from(err)),
                })?;

                Ok(db)
            }

            async fn get_entity_by_slug(
                &self,
                entity_slug: &str,
            ) -> Result<InstantiatedEntity, AybError> {
                let entity: InstantiatedEntity = sqlx::query_as(
                    r#"
SELECT
    id,
    slug,
    entity_type,
    display_name,
    description,
    organization,
    location,
    links,
    created_at
FROM entity
WHERE slug = $1
        "#,
                )
                .bind(entity_slug)
                .fetch_one(&self.pool)
                .await
                .or_else(|err| match err {
                    sqlx::Error::RowNotFound => Err(AybError::RecordNotFound {
                        id: entity_slug.into(),
                        record_type: "entity".into(),
                    }),
                    _ => Err(AybError::from(err)),
                })?;

                Ok(entity)
            }

            async fn get_entity_by_id(
                &self,
                entity_id: i32,
            ) -> Result<InstantiatedEntity, AybError> {
                let entity: InstantiatedEntity = sqlx::query_as(
                    r#"
SELECT
    id,
    slug,
    entity_type,
    display_name,
    description,
    organization,
    location,
    links,
    created_at
FROM entity
WHERE id = $1
        "#,
                )
                .bind(entity_id)
                .fetch_one(&self.pool)
                .await
                .or_else(|err| match err {
                    sqlx::Error::RowNotFound => Err(AybError::RecordNotFound {
                        id: entity_id.to_string(),
                        record_type: "entity".into(),
                    }),
                    _ => Err(AybError::from(err)),
                })?;

                Ok(entity)
            }

            async fn get_entity_database_permission(&self, entity: &InstantiatedEntity, database: &InstantiatedDatabase) -> Result<Option<EntityDatabasePermission>, AybError> {
                let permission: Option<EntityDatabasePermission> = sqlx::query_as(
                    r#"
SELECT
    entity_id,
    database_id,
    sharing_level
FROM entity_database_permission
WHERE entity_id = $1
  AND database_id = $2
        "#,
                )
                .bind(entity.id)
                .bind(database.id)
                .fetch_optional(&self.pool)
                .await?;

                Ok(permission)
            }

            async fn update_database_by_id(&self, database_id: i32, database: &PartialDatabase) -> Result<InstantiatedDatabase, AybError> {
                let mut query = QueryBuilder::new("UPDATE database SET");
                let mut updated_field = false;
                let pairs = vec![
                    ("public_sharing_level", &database.public_sharing_level),
                ];

                for (key, current) in pairs.iter() {
                    let Some(current) = current else {
                        continue;
                    };

                    if updated_field {
                        query.push(",");
                    }

                    // Keys are hard-coded, and are not open to SQL injection
                    query.push(format!(" {} = ", key));
                    query.push_bind(current);
                    updated_field = true;
                }

                query.push(" WHERE database.id = ");
                query.push_bind(database_id);
                query.push(" RETURNING id, entity_id, slug, db_type, public_sharing_level, created_at;");

                let database: InstantiatedDatabase = query.build_query_as()
                    .fetch_one(&self.pool)
                    .await
                    .or_else(|err| match err {
                        sqlx::Error::RowNotFound => Err(AybError::RecordNotFound {
                            id: database_id.to_string(),
                            record_type: "database".into(),
                        }),
                        _ => Err(AybError::from(err)),
                    })?;

                Ok(database)
            }

            async fn update_entity_by_id(&self, entity_id: i32, entity: &PartialEntity) -> Result<InstantiatedEntity, AybError> {
                let mut query = QueryBuilder::new("UPDATE entity SET");
                let mut updated_field = false;
                let pairs = vec![
                    ("description", &entity.description),
                    ("organization", &entity.organization),
                    ("location", &entity.location),
                    ("display_name", &entity.display_name),
                ];

                for (key, current) in pairs.iter() {
                    let Some(current) = current else {
                        continue;
                    };

                    if updated_field {
                        query.push(",");
                    }

                    // Keys are hard-coded, and are not open to SQL injection
                    query.push(format!(" {} = ", key));
                    query.push_bind(current);
                    updated_field = true;
                }

                if let Some(links) = &entity.links {
                    if updated_field {
                        query.push(",");
                    }

                    query.push(" links = ");
                    if links.is_none() {
                        query.push("NULL");
                    } else {
                        query.push_bind(serde_json::to_value(links)?);
                    }
                }

                query.push(" WHERE entity.id = ");
                query.push_bind(entity_id);
                query.push(" RETURNING id, slug, entity_type, display_name, description, organization, location, links, created_at;");

                let entity: InstantiatedEntity = query.build_query_as()
                    .fetch_one(&self.pool)
                    .await
                    .or_else(|err| match err {
                        sqlx::Error::RowNotFound => Err(AybError::RecordNotFound {
                            id: entity_id.to_string(),
                            record_type: "entity".into(),
                        }),
                        _ => Err(AybError::from(err)),
                    })?;

                Ok(entity)
            }

            async fn update_or_create_entity_database_permission(
                &self,
                permission: &EntityDatabasePermission,
            ) -> Result<(), AybError> {
                sqlx::query(
                    r#"
INSERT INTO entity_database_permission (entity_id, database_id, sharing_level)
VALUES ($1, $2, $3)
ON CONFLICT (entity_id, database_id) DO UPDATE
    SET sharing_level = $3
            "#,
                )
                    .bind(permission.entity_id)
                    .bind(permission.database_id)
                    .bind(permission.sharing_level)
                    .execute(&self.pool)
                    .await?;
                Ok(())
            }



            async fn get_or_create_entity(&self, entity: &Entity) -> Result<InstantiatedEntity, AybError> {
                // Get or create logic inspired by https://stackoverflow.com/a/66337293
                let mut tx = self.pool.begin().await?;
                sqlx::query(
                    r#"
INSERT INTO entity ( slug, entity_type, created_at )
VALUES ( $1, $2, $3 )
ON CONFLICT (slug) DO UPDATE
    SET entity_type = $2
    WHERE false;
                "#,
                )
                .bind(&entity.slug)
                .bind(entity.entity_type)
                .bind(entity.created_at)
                .execute(&mut *tx)
                .await?;
                let entity: InstantiatedEntity = sqlx::query_as(
                    r#"
SELECT id, slug, entity_type, display_name, description, organization, location, links, created_at
FROM entity
WHERE slug = $1;
                "#,
                )
                .bind(&entity.slug)
                .fetch_one(&mut *tx)
                .await?;
                tx.commit().await?;
                Ok(entity)
            }

            async fn list_authentication_methods(
                &self,
                entity: &InstantiatedEntity,
            ) -> Result<Vec<InstantiatedAuthenticationMethod>, AybError> {
                let methods: Vec<InstantiatedAuthenticationMethod> = sqlx::query_as(
                    r#"
SELECT
    id,
    entity_id,
    method_type,
    status,
    email_address
FROM authentication_method
WHERE entity_id = $1
        "#,
                )
                .bind(entity.id)
                .fetch_all(&self.pool)
                .await?;

                Ok(methods)
            }

            async fn list_databases_by_entity(
                &self,
                entity: &InstantiatedEntity,
            ) -> Result<Vec<InstantiatedDatabase>, AybError> {
                let databases: Vec<InstantiatedDatabase> = sqlx::query_as(
                    r#"
SELECT
    id,
    entity_id,
    slug,
    db_type,
    public_sharing_level,
    created_at
FROM database
WHERE database.entity_id = $1
ORDER BY id DESC
                    "#,
                )
                .bind(entity.id)
                .fetch_all(&self.pool)
                .await?;

                Ok(databases)
            }

            async fn list_recent_public_databases(
                &self,
                limit: i64,
            ) -> Result<Vec<DatabaseWithEntity>, AybError> {
                let [fork, read_only] = PublicSharingLevel::DISCOVERABLE;
                // Order by ID because databases that predate `created_at`
                // don't have a timestamp.
                let databases: Vec<DatabaseWithEntity> = sqlx::query_as(
                    r#"
SELECT
    entity.slug AS entity_slug,
    database.slug,
    database.db_type,
    database.created_at
FROM database
JOIN entity ON database.entity_id = entity.id
WHERE database.public_sharing_level IN ($1, $2)
ORDER BY database.id DESC
LIMIT $3
                    "#,
                )
                .bind(fork as i16)
                .bind(read_only as i16)
                .bind(limit)
                .fetch_all(&self.pool)
                .await?;

                Ok(databases)
            }

            async fn list_database_permissions(
                &self,
                database: &InstantiatedDatabase,
            ) -> Result<Vec<DatabasePermission>, AybError> {
                let permissions: Vec<(String, i16)> = sqlx::query_as(
                    r#"
SELECT
    entity.slug,
    entity_database_permission.sharing_level
FROM entity_database_permission
JOIN entity ON entity_database_permission.entity_id = entity.id
WHERE entity_database_permission.database_id = $1
                    "#,
                )
                .bind(database.id)
                .fetch_all(&self.pool)
                .await?;

                let sharing_entries = permissions
                    .into_iter()
                    .map(|(entity_slug, sharing_level)| {
                        let sharing_level_enum = EntityDatabaseSharingLevel::try_from(sharing_level)
                            .map_err(|_| AybError::Other {
                                message: format!("Invalid sharing level: {}", sharing_level),
                            })?;
                        Ok(DatabasePermission {
                            entity_slug,
                            sharing_level: sharing_level_enum.to_str().to_string(),
                        })
                    })
                    .collect::<Result<Vec<_>, AybError>>()?;

                Ok(sharing_entries)
            }

            async fn list_api_tokens(
                &self,
                entity: &InstantiatedEntity,
            ) -> Result<Vec<APITokenWithDatabase>, AybError> {
                let tokens: Vec<APITokenWithDatabase> = sqlx::query_as(
                    r#"
SELECT
    api_token.short_token,
    api_token.database_id,
    database.slug as database_slug,
    entity.slug as entity_slug,
    api_token.query_permission_level,
    api_token.app_name,
    api_token.created_at,
    api_token.expires_at,
    api_token.revoked_at
FROM api_token
LEFT JOIN database ON api_token.database_id = database.id
LEFT JOIN entity ON database.entity_id = entity.id
WHERE api_token.entity_id = $1
  AND api_token.revoked_at IS NULL
  AND (api_token.expires_at IS NULL OR api_token.expires_at > CURRENT_TIMESTAMP)
ORDER BY api_token.created_at DESC NULLS LAST
                    "#,
                )
                .bind(entity.id)
                .fetch_all(&self.pool)
                .await?;

                Ok(tokens)
            }

            async fn revoke_api_token(
                &self,
                entity: &InstantiatedEntity,
                short_token: &str,
            ) -> Result<(), AybError> {
                let result = sqlx::query(
                    r#"
UPDATE api_token
SET revoked_at = CURRENT_TIMESTAMP
WHERE short_token = $1 AND entity_id = $2 AND revoked_at IS NULL
                    "#,
                )
                .bind(short_token)
                .bind(entity.id)
                .execute(&self.pool)
                .await?;

                if result.rows_affected() == 0 {
                    return Err(AybError::RecordNotFound {
                        id: short_token.into(),
                        record_type: "api_token".into(),
                    });
                }

                Ok(())
            }

            async fn create_oauth_authorization_request(
                &self,
                request: &NewOAuthAuthorizationRequest,
            ) -> Result<OAuthAuthorizationRequest, AybError> {
                let auth_request: OAuthAuthorizationRequest = sqlx::query_as(
                    r#"
INSERT INTO oauth_authorization_request (
    code, entity_id, code_challenge, redirect_uri, app_name,
    requested_query_permission_level, state, database_id,
    query_permission_level, expires_at
)
VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
RETURNING code, entity_id, code_challenge, redirect_uri, app_name,
    requested_query_permission_level, state, database_id,
    query_permission_level, created_at, expires_at, used_at
                    "#,
                )
                .bind(&request.code)
                .bind(request.entity_id)
                .bind(&request.code_challenge)
                .bind(&request.redirect_uri)
                .bind(&request.app_name)
                .bind(request.requested_query_permission_level)
                .bind(&request.state)
                .bind(request.database_id)
                .bind(request.query_permission_level)
                .bind(request.expires_at)
                .fetch_one(&self.pool)
                .await?;

                Ok(auth_request)
            }

            async fn get_oauth_authorization_request(
                &self,
                code: &str,
            ) -> Result<OAuthAuthorizationRequestWithDatabase, AybError> {
                let auth_request: OAuthAuthorizationRequestWithDatabase = sqlx::query_as(
                    r#"
SELECT oauth_authorization_request.code,
    oauth_authorization_request.entity_id,
    oauth_authorization_request.code_challenge,
    oauth_authorization_request.redirect_uri,
    oauth_authorization_request.app_name,
    oauth_authorization_request.requested_query_permission_level,
    oauth_authorization_request.state,
    oauth_authorization_request.database_id,
    oauth_authorization_request.query_permission_level,
    oauth_authorization_request.created_at,
    oauth_authorization_request.expires_at,
    oauth_authorization_request.used_at,
    database.slug as database_slug,
    entity.slug as entity_slug
FROM oauth_authorization_request
JOIN database ON oauth_authorization_request.database_id = database.id
JOIN entity ON database.entity_id = entity.id
WHERE oauth_authorization_request.code = $1
                    "#,
                )
                .bind(code)
                .fetch_one(&self.pool)
                .await
                .or_else(|err| match err {
                    sqlx::Error::RowNotFound => Err(AybError::RecordNotFound {
                        id: code.into(),
                        record_type: "oauth_authorization_request".into(),
                    }),
                    _ => Err(AybError::from(err)),
                })?;

                Ok(auth_request)
            }

            async fn mark_oauth_authorization_request_used(
                &self,
                code: &str,
            ) -> Result<(), AybError> {
                let result = sqlx::query(
                    r#"
UPDATE oauth_authorization_request
SET used_at = CURRENT_TIMESTAMP
WHERE code = $1 AND used_at IS NULL
                    "#,
                )
                .bind(code)
                .execute(&self.pool)
                .await?;

                if result.rows_affected() == 0 {
                    return Err(AybError::InvalidToken {
                        message: "Authorization code has already been used or does not exist".into(),
                    });
                }

                Ok(())
            }

        }
    };
}

#[derive(Clone)]
struct SqliteAybDb {
    pub pool: Pool<Sqlite>,
}

impl SqliteAybDb {
    pub const DUPLICATE_CONSTRAINT_ERROR_CODE: &'static str = "2067";

    pub async fn connect(url: String) -> SqliteAybDb {
        let connection_options = SqliteConnectOptions::from_str(&url)
            .expect("Unable to interpret SQLite connection uri")
            .create_if_missing(true);
        let pool = SqlitePoolOptions::new()
            .connect_with(connection_options)
            .await
            .expect("Unable to connect to database");
        migrate!("./migrations/sqlite")
            .run(&pool)
            .await
            .expect("Unable to run migrations");
        Self { pool }
    }
}

implement_ayb_db!(SqliteAybDb);

#[derive(Clone)]
struct PostgresAybDb {
    pub pool: Pool<Postgres>,
}

impl PostgresAybDb {
    pub const DUPLICATE_CONSTRAINT_ERROR_CODE: &'static str = "23505";

    pub async fn connect(url: String) -> PostgresAybDb {
        let pool = PgPoolOptions::new()
            .max_connections(20)
            .connect(&url)
            .await
            .expect("Unable to connect to database");
        migrate!("./migrations/postgres")
            .run(&pool)
            .await
            .expect("Unable to run migrations");
        Self { pool }
    }
}

implement_ayb_db!(PostgresAybDb);

pub async fn connect_to_ayb_db(url: String) -> Result<Box<dyn AybDb>, AybError> {
    if url.starts_with("sqlite") {
        Ok(Box::new(SqliteAybDb::connect(url).await))
    } else if url.starts_with("postgres") {
        Ok(Box::new(PostgresAybDb::connect(url).await))
    } else {
        Err(AybError::Other {
            message: format!(
                "Database type for {url} is not supported (currently only SQLite and PostgreSQL)"
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ayb_db::models::{DBType, EntityType};
    use chrono::{Duration, NaiveDateTime, Utc};

    fn entity(slug: &str, created_at: NaiveDateTime) -> Entity {
        Entity {
            slug: slug.to_string(),
            entity_type: EntityType::User as i16,
            display_name: None,
            description: None,
            organization: None,
            location: None,
            links: None,
            created_at: Some(created_at),
        }
    }

    #[tokio::test]
    async fn created_at_is_set_once_and_optional() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}/ayb.sqlite", dir.path().display());
        let ayb_db = SqliteAybDb::connect(url).await;
        let created_at = Utc::now().naive_utc();

        let created = ayb_db
            .get_or_create_entity(&entity("new", created_at))
            .await
            .unwrap();
        assert_eq!(created.created_at, Some(created_at));

        // Logging in again calls `get_or_create_entity` with a later
        // timestamp, which shouldn't overwrite the original one.
        let existing = ayb_db
            .get_or_create_entity(&entity("new", created_at + Duration::days(1)))
            .await
            .unwrap();
        assert_eq!(existing.id, created.id);
        assert_eq!(existing.created_at, Some(created_at));

        let database = ayb_db
            .create_database(&Database {
                entity_id: created.id,
                slug: "test.sqlite".to_string(),
                db_type: DBType::Sqlite as i16,
                public_sharing_level: PublicSharingLevel::NoAccess as i16,
                created_at: Some(created_at),
            })
            .await
            .unwrap();
        assert_eq!(database.created_at, Some(created_at));

        // Rows that predate the `created_at` migration have no timestamp.
        sqlx::query("INSERT INTO entity ( slug, entity_type ) VALUES ( 'old', 0 )")
            .execute(&ayb_db.pool)
            .await
            .unwrap();
        let old = ayb_db.get_entity_by_slug("old").await.unwrap();
        assert_eq!(old.created_at, None);
    }
}
