use axum::{extract::State, routing::{get, post}, Json, Router};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{
    auth::{create_token, md5_hex, Claims},
    error::{ApiResult, AppError},
    routes::access::{
        ensure_access_tables, get_user_access_context, record_audit_log, AccessPermissions,
    },
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/login", post(login))
        .route("/me", get(me))
}

#[derive(Deserialize)]
struct LoginRequest {
    username: String,
    password: String,
}

#[derive(FromRow)]
struct UserRow {
    id: i32,
    cliente_id: i32,
    nome: String,
    username: String,
    role: String,
    ativo: i32,
    user_ativo: i32,
    kds_sector: String,
    kds_category_ids: String,
    store_name: Option<String>,
    store_sigla: Option<String>,
}

#[derive(Serialize)]
struct AuthUser {
    id: i32,
    cliente_id: i32,
    nome: String,
    username: String,
    role: String,
    profile_name: String,
    permissions: AccessPermissions,
    kds_sector: String,
    kds_category_ids: Vec<i32>,
    store_name: String,
    store_sigla: String,
}

#[derive(Serialize)]
struct LoginResponse {
    token: String,
    user: AuthUser,
}

async fn login(
    State(state): State<AppState>,
    Json(payload): Json<LoginRequest>,
) -> ApiResult<Json<LoginResponse>> {
    ensure_access_tables(&state.db).await;
    let password_md5 = md5_hex(&payload.password);

    let row = sqlx::query_as::<_, UserRow>(
        r#"
        SELECT d.id, d.cliente_id,
               COALESCE(NULLIF(d.nome, ''), d.username) AS nome,
               d.username, d.role,
               CAST(IFNULL(dc.ativo, 1) AS SIGNED) AS ativo,
               CAST(IFNULL(d.user_ativo, 1) AS SIGNED) AS user_ativo,
               COALESCE(d.kds_sector, '') AS kds_sector,
               COALESCE(d.kds_category_ids, '[]') AS kds_category_ids,
               dc.nome AS store_name, dc.sigla AS store_sigla
        FROM deliv_user_cliente AS d
        LEFT JOIN deliv_cliente AS dc ON dc.id = d.cliente_id
        WHERE d.username = ? AND d.password = ?
        LIMIT 1
        "#,
    )
    .bind(payload.username.trim())
    .bind(&password_md5)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Usuário ou senha inválidos".into()))?;

    if row.role != "master" && row.ativo == 0 {
        return Err(AppError::Forbidden("Acesso da loja bloqueado".into()));
    }
    if row.user_ativo == 0 {
        return Err(AppError::Forbidden(
            "Seu usuário foi desativado pelo administrador da loja.".into(),
        ));
    }

    let (profile_name, permissions) =
        get_user_access_context(&state.db, row.id, &row.role).await;

    let token = create_token(
        row.id,
        row.cliente_id,
        &row.username,
        &row.role,
        &state.jwt_secret,
    )?;

    let login_claims = Claims {
        sub: row.id,
        cliente_id: row.cliente_id,
        username: row.username.clone(),
        role: row.role.clone(),
        exp: 0,
    };
    record_audit_log(
        &state.db,
        &login_claims,
        "acessos",
        "login",
        row.id,
        &row.nome,
        &format!("Login realizado ({})", profile_name),
    )
    .await;

    Ok(Json(LoginResponse {
        token,
        user: AuthUser {
            id: row.id,
            cliente_id: row.cliente_id,
            nome: row.nome,
            username: row.username,
            role: row.role,
            profile_name,
            permissions,
            kds_sector: row.kds_sector,
            kds_category_ids: serde_json::from_str(&row.kds_category_ids).unwrap_or_default(),
            store_name: row.store_name.unwrap_or_else(|| "Fortal Delivery".into()),
            store_sigla: row.store_sigla.unwrap_or_default(),
        },
    }))
}

async fn me(State(state): State<AppState>, claims: Claims) -> ApiResult<Json<AuthUser>> {
    ensure_access_tables(&state.db).await;
    let row = sqlx::query_as::<_, UserRow>(
        r#"
        SELECT d.id, d.cliente_id,
               COALESCE(NULLIF(d.nome, ''), d.username) AS nome,
               d.username, d.role,
               CAST(IFNULL(dc.ativo, 1) AS SIGNED) AS ativo,
               CAST(IFNULL(d.user_ativo, 1) AS SIGNED) AS user_ativo,
               COALESCE(d.kds_sector, '') AS kds_sector,
               COALESCE(d.kds_category_ids, '[]') AS kds_category_ids,
               dc.nome AS store_name, dc.sigla AS store_sigla
        FROM deliv_user_cliente AS d
        LEFT JOIN deliv_cliente AS dc ON dc.id = d.cliente_id
        WHERE d.id = ?
        LIMIT 1
        "#,
    )
    .bind(claims.sub)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::Unauthorized("Usuário não encontrado".into()))?;

    let (profile_name, permissions) =
        get_user_access_context(&state.db, row.id, &row.role).await;

    Ok(Json(AuthUser {
        id: row.id,
        cliente_id: row.cliente_id,
        nome: row.nome,
        username: row.username,
        role: row.role,
        profile_name,
        permissions,
        kds_sector: row.kds_sector,
        kds_category_ids: serde_json::from_str(&row.kds_category_ids).unwrap_or_default(),
        store_name: row.store_name.unwrap_or_else(|| "Fortal Delivery".into()),
        store_sigla: row.store_sigla.unwrap_or_default(),
    }))
}
