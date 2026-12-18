use axum::{
    extract::{Path, Query, State},
    routing::{get, post, put},
    Json, Router,
};
use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{
    auth::{md5_hex, Claims},
    error::{ApiResult, AppError},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/access/profiles", get(list_profiles).post(create_profile))
        .route(
            "/access/profiles/{id}",
            put(update_profile).delete(delete_profile),
        )
        .route("/access/users", get(list_store_users).post(create_store_user))
        .route(
            "/access/users/{id}",
            put(update_store_user).delete(delete_store_user),
        )
        .route("/audit-logs", get(list_audit_logs))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessPermissions {
    #[serde(default = "default_true")]
    pub view_dashboard: bool,
    #[serde(default = "default_true")]
    pub manage_orders: bool,
    #[serde(default)]
    pub cancel_orders: bool,
    #[serde(default = "default_true")]
    pub manage_tables: bool,
    #[serde(default)]
    pub manage_logistics: bool,
    #[serde(default = "default_true")]
    pub view_menu: bool,
    #[serde(default)]
    pub edit_products: bool,
    #[serde(default)]
    pub edit_prices: bool,
    #[serde(default)]
    pub manage_coupons: bool,
    #[serde(default)]
    pub view_reports: bool,
    #[serde(default)]
    pub manage_company: bool,
    #[serde(default)]
    pub manage_settings: bool,
    #[serde(default)]
    pub manage_access: bool,
    #[serde(default)]
    pub manage_cash_register: bool,
}

fn default_true() -> bool {
    true
}

impl AccessPermissions {
    pub fn admin_all() -> Self {
        Self {
            view_dashboard: true,
            manage_orders: true,
            cancel_orders: true,
            manage_tables: true,
            manage_logistics: true,
            view_menu: true,
            edit_products: true,
            edit_prices: true,
            manage_coupons: true,
            view_reports: true,
            manage_company: true,
            manage_settings: true,
            manage_access: true,
            manage_cash_register: true,
        }
    }

    pub fn manager_default() -> Self {
        Self {
            view_dashboard: true,
            manage_orders: true,
            cancel_orders: true,
            manage_tables: true,
            manage_logistics: true,
            view_menu: true,
            edit_products: true,
            edit_prices: true,
            manage_coupons: true,
            view_reports: true,
            manage_company: true,
            manage_settings: false,
            manage_access: false,
            manage_cash_register: true,
        }
    }

    pub fn finance_default() -> Self {
        Self {
            view_dashboard: true,
            manage_orders: false,
            cancel_orders: false,
            manage_tables: false,
            manage_logistics: false,
            view_menu: true,
            edit_products: false,
            edit_prices: false,
            manage_coupons: false,
            view_reports: true,
            manage_company: false,
            manage_settings: false,
            manage_access: false,
            manage_cash_register: true,
        }
    }

    pub fn seller_default() -> Self {
        Self {
            view_dashboard: false,
            manage_orders: true,
            cancel_orders: false,
            manage_tables: true,
            manage_logistics: false,
            view_menu: true,
            edit_products: false,
            edit_prices: false,
            manage_coupons: false,
            view_reports: false,
            manage_company: false,
            manage_settings: false,
            manage_access: false,
            manage_cash_register: false,
        }
    }

    pub fn kitchen_default() -> Self {
        Self {
            view_dashboard: false,
            manage_orders: true,
            cancel_orders: false,
            manage_tables: false,
            manage_logistics: false,
            view_menu: false,
            edit_products: false,
            edit_prices: false,
            manage_coupons: false,
            view_reports: false,
            manage_company: false,
            manage_settings: false,
            manage_access: false,
            manage_cash_register: false,
        }
    }
}

pub async fn ensure_access_tables(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_access_profiles (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            nome VARCHAR(80) NOT NULL,
            descricao VARCHAR(200) NOT NULL DEFAULT '',
            is_system TINYINT(1) NOT NULL DEFAULT 0,
            permissions_json TEXT NOT NULL,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            KEY idx_ap_cliente (cliente_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_audit_logs (
            id BIGINT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            user_id INT NOT NULL DEFAULT 0,
            username VARCHAR(120) NOT NULL,
            user_role VARCHAR(80) NOT NULL DEFAULT '',
            module VARCHAR(60) NOT NULL,
            action VARCHAR(40) NOT NULL,
            entity_id VARCHAR(64) NOT NULL DEFAULT '',
            entity_name VARCHAR(200) NOT NULL DEFAULT '',
            details TEXT NOT NULL,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            KEY idx_al_cliente_date (cliente_id, created_at),
            KEY idx_al_module (cliente_id, module)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        "ALTER TABLE deliv_user_cliente ADD COLUMN IF NOT EXISTS nome VARCHAR(120) NOT NULL DEFAULT ''",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user_cliente ADD COLUMN IF NOT EXISTS profile_id INT NULL",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user_cliente ADD COLUMN IF NOT EXISTS user_ativo TINYINT(1) NOT NULL DEFAULT 1",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user_cliente ADD COLUMN IF NOT EXISTS password_plain VARCHAR(120) NOT NULL DEFAULT ''",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user_cliente ADD COLUMN IF NOT EXISTS kds_sector VARCHAR(40) NOT NULL DEFAULT ''",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_user_cliente ADD COLUMN IF NOT EXISTS kds_category_ids TEXT NULL",
    )
    .execute(db)
    .await;
}

pub async fn ensure_default_profiles(db: &sqlx::MySqlPool, cliente_id: i32) {
    ensure_access_tables(db).await;
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_access_profiles WHERE cliente_id = ?",
    )
    .bind(cliente_id)
    .fetch_one(db)
    .await
    .unwrap_or(0);

    if count > 0 {
        // Garante que lojas existentes também recebam o perfil Financeiro padrão se ainda não tiverem
        let has_fin: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM deliv_access_profiles WHERE cliente_id = ? AND LOWER(nome) = 'financeiro'",
        )
        .bind(cliente_id)
        .fetch_one(db)
        .await
        .unwrap_or(1);
        if has_fin == 0 {
            let json_str = serde_json::to_string(&AccessPermissions::finance_default())
                .unwrap_or_else(|_| "{}".into());
            let _ = sqlx::query(
                "INSERT INTO deliv_access_profiles (cliente_id, nome, descricao, is_system, permissions_json) VALUES (?, 'Financeiro', 'Abre e fecha o caixa diário, acompanha relatórios e faturamento.', 1, ?)",
            )
            .bind(cliente_id)
            .bind(json_str)
            .execute(db)
            .await;
        }
        return;
    }

    let defaults = [
        (
            "Administrador",
            "Acesso total ao sistema, caixa, preços, descontos, configurações e logs.",
            AccessPermissions::admin_all(),
        ),
        (
            "Gerente",
            "Gerencia operação, caixa diário, cardápio, preços, cupons e relatórios.",
            AccessPermissions::manager_default(),
        ),
        (
            "Financeiro",
            "Abre e fecha o caixa diário, acompanha relatórios e faturamento.",
            AccessPermissions::finance_default(),
        ),
        (
            "Vendedor / Atendente",
            "Atende pedidos e mesas. Não pode abrir/fechar caixa, alterar preços ou configurações.",
            AccessPermissions::seller_default(),
        ),
        (
            "Cozinha",
            "Visualiza e atualiza apenas a fila de pedidos e preparo (KDS).",
            AccessPermissions::kitchen_default(),
        ),
    ];

    for (nome, desc, perms) in defaults {
        let json_str = serde_json::to_string(&perms).unwrap_or_else(|_| "{}".into());
        let _ = sqlx::query(
            r#"
            INSERT INTO deliv_access_profiles (cliente_id, nome, descricao, is_system, permissions_json)
            VALUES (?, ?, ?, 1, ?)
            "#,
        )
        .bind(cliente_id)
        .bind(nome)
        .bind(desc)
        .bind(json_str)
        .execute(db)
        .await;
    }
}

pub async fn get_user_access_context(
    db: &sqlx::MySqlPool,
    user_id: i32,
    role: &str,
) -> (String, AccessPermissions) {
    ensure_access_tables(db).await;
    if role == "master" {
        return ("Master".into(), AccessPermissions::admin_all());
    }

    let row: Option<(Option<i32>, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT u.profile_id, p.nome, p.permissions_json
        FROM deliv_user_cliente AS u
        LEFT JOIN deliv_access_profiles AS p ON p.id = u.profile_id
        WHERE u.id = ?
        LIMIT 1
        "#,
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    if let Some((Some(_pid), Some(pname), Some(pjson))) = row {
        if let Ok(perms) = serde_json::from_str::<AccessPermissions>(&pjson) {
            return (pname, perms);
        }
    }

    ("Administrador".into(), AccessPermissions::admin_all())
}

pub async fn require_permission<F>(
    db: &sqlx::MySqlPool,
    claims: &Claims,
    check: F,
    denied_msg: &str,
) -> ApiResult<()>
where
    F: FnOnce(&AccessPermissions) -> bool,
{
    let (_pname, perms) = get_user_access_context(db, claims.sub, &claims.role).await;
    if !check(&perms) {
        return Err(AppError::Forbidden(denied_msg.to_string()));
    }
    Ok(())
}

pub async fn record_audit_log(
    db: &sqlx::MySqlPool,
    claims: &Claims,
    module: &str,
    action: &str,
    entity_id: impl ToString,
    entity_name: &str,
    details: &str,
) {
    ensure_access_tables(db).await;
    let (profile_name, _) = get_user_access_context(db, claims.sub, &claims.role).await;
    let _ = sqlx::query(
        r#"
        INSERT INTO deliv_audit_logs
            (cliente_id, user_id, username, user_role, module, action, entity_id, entity_name, details)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(claims.sub)
    .bind(&claims.username)
    .bind(&profile_name)
    .bind(module)
    .bind(action)
    .bind(entity_id.to_string())
    .bind(entity_name.chars().take(195).collect::<String>())
    .bind(details)
    .execute(db)
    .await;
}

// ======================= PERFIS DE ACESSO =======================

#[derive(FromRow)]
struct ProfileRow {
    id: i32,
    nome: String,
    descricao: String,
    is_system: i32,
    permissions_json: String,
    users_count: i64,
}

#[derive(Serialize)]
struct ProfileDto {
    id: i32,
    nome: String,
    descricao: String,
    is_system: bool,
    permissions: AccessPermissions,
    users_count: i64,
}

#[derive(Deserialize)]
struct ProfilePayload {
    nome: String,
    #[serde(default)]
    descricao: String,
    permissions: AccessPermissions,
}

async fn list_profiles(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<ProfileDto>>> {
    ensure_default_profiles(&state.db, claims.cliente_id).await;
    let rows = sqlx::query_as::<_, ProfileRow>(
        r#"
        SELECT p.id, p.nome, p.descricao,
               CAST(COALESCE(p.is_system, 0) AS SIGNED) AS is_system,
               p.permissions_json,
               (SELECT COUNT(*) FROM deliv_user_cliente u WHERE u.profile_id = p.id) AS users_count
        FROM deliv_access_profiles AS p
        WHERE p.cliente_id = ?
        ORDER BY p.is_system DESC, p.id ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let list = rows
        .into_iter()
        .map(|r| ProfileDto {
            id: r.id,
            nome: r.nome,
            descricao: r.descricao,
            is_system: r.is_system != 0,
            permissions: serde_json::from_str(&r.permissions_json)
                .unwrap_or_else(|_| AccessPermissions::seller_default()),
            users_count: r.users_count,
        })
        .collect();

    Ok(Json(list))
}

async fn create_profile(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<ProfilePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access,
        "Seu perfil não tem permissão para criar perfis de acesso.",
    )
    .await?;
    ensure_default_profiles(&state.db, claims.cliente_id).await;

    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(AppError::BadRequest("Informe o nome do perfil.".into()));
    }
    let perms_json = serde_json::to_string(&p.permissions)
        .map_err(|e| AppError::Internal(format!("Erro ao serializar permissões: {e}")))?;

    let res = sqlx::query(
        r#"
        INSERT INTO deliv_access_profiles (cliente_id, nome, descricao, is_system, permissions_json)
        VALUES (?, ?, ?, 0, ?)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(nome)
    .bind(p.descricao.trim())
    .bind(&perms_json)
    .execute(&state.db)
    .await?;

    let new_id = res.last_insert_id() as i32;
    record_audit_log(
        &state.db,
        &claims,
        "acessos",
        "criar",
        new_id,
        nome,
        &format!("Perfil de acesso '{}' criado.", nome),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true, "id": new_id })))
}

async fn update_profile(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<ProfilePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access,
        "Seu perfil não tem permissão para editar perfis de acesso.",
    )
    .await?;
    ensure_access_tables(&state.db).await;

    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(AppError::BadRequest("Informe o nome do perfil.".into()));
    }
    let perms_json = serde_json::to_string(&p.permissions)
        .map_err(|e| AppError::Internal(format!("Erro ao serializar permissões: {e}")))?;

    sqlx::query(
        r#"
        UPDATE deliv_access_profiles
        SET nome = ?, descricao = ?, permissions_json = ?
        WHERE id = ? AND cliente_id = ?
        "#,
    )
    .bind(nome)
    .bind(p.descricao.trim())
    .bind(&perms_json)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    record_audit_log(
        &state.db,
        &claims,
        "acessos",
        "editar",
        id,
        nome,
        &format!("Permissões do perfil '{}' atualizadas.", nome),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_profile(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access,
        "Seu perfil não tem permissão para excluir perfis de acesso.",
    )
    .await?;
    ensure_access_tables(&state.db).await;

    let in_use: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_user_cliente WHERE profile_id = ? AND cliente_id = ?",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);
    if in_use > 0 {
        return Err(AppError::BadRequest(
            "Existem usuários vinculados a este perfil. Troque o perfil deles antes de excluir.".into(),
        ));
    }

    let pname: Option<String> = sqlx::query_scalar(
        "SELECT nome FROM deliv_access_profiles WHERE id = ? AND cliente_id = ?",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    sqlx::query("DELETE FROM deliv_access_profiles WHERE id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

    record_audit_log(
        &state.db,
        &claims,
        "acessos",
        "excluir",
        id,
        pname.as_deref().unwrap_or("Perfil"),
        &format!("Perfil '{}' excluído.", pname.as_deref().unwrap_or("")),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= USUÁRIOS DA LOJA =======================

#[derive(FromRow)]
struct StoreUserRow {
    id: i32,
    nome: String,
    username: String,
    role: String,
    profile_id: Option<i32>,
    profile_name: String,
    ativo: i32,
    kds_sector: String,
    kds_category_ids: String,
    password_plain: String,
}

#[derive(Serialize)]
struct StoreUserDto {
    id: i32,
    nome: String,
    username: String,
    role: String,
    profile_id: Option<i32>,
    profile_name: String,
    ativo: i32,
    kds_sector: String,
    kds_category_ids: Vec<i32>,
    password_plain: String,
}

#[derive(Deserialize)]
struct CreateStoreUserPayload {
    nome: String,
    username: String,
    password: String,
    profile_id: Option<i32>,
    #[serde(default)]
    kds_sector: String,
    #[serde(default)]
    kds_category_ids: Vec<i32>,
}

#[derive(Deserialize)]
struct UpdateStoreUserPayload {
    nome: String,
    username: String,
    password: Option<String>,
    profile_id: Option<i32>,
    ativo: i32,
    #[serde(default)]
    kds_sector: String,
    #[serde(default)]
    kds_category_ids: Vec<i32>,
}

async fn list_store_users(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<StoreUserDto>>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access,
        "Seu perfil não tem permissão para gerenciar usuários.",
    )
    .await?;
    ensure_default_profiles(&state.db, claims.cliente_id).await;

    let rows = sqlx::query_as::<_, StoreUserRow>(
        r#"
        SELECT u.id,
               COALESCE(NULLIF(u.nome, ''), u.username) AS nome,
               u.username,
               u.role,
               u.profile_id,
               COALESCE(p.nome, 'Administrador') AS profile_name,
               CAST(COALESCE(u.user_ativo, 1) AS SIGNED) AS ativo,
               COALESCE(u.kds_sector, '') AS kds_sector,
               COALESCE(u.kds_category_ids, '[]') AS kds_category_ids,
               COALESCE(u.password_plain, '') AS password_plain
        FROM deliv_user_cliente AS u
        LEFT JOIN deliv_access_profiles AS p ON p.id = u.profile_id
        WHERE u.cliente_id = ? AND u.role != 'master'
        ORDER BY u.id ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let list = rows
        .into_iter()
        .map(|r| StoreUserDto {
            id: r.id,
            nome: r.nome,
            username: r.username,
            role: r.role,
            profile_id: r.profile_id,
            profile_name: r.profile_name,
            ativo: r.ativo,
            kds_sector: r.kds_sector,
            kds_category_ids: serde_json::from_str(&r.kds_category_ids).unwrap_or_default(),
            password_plain: r.password_plain,
        })
        .collect();

    Ok(Json(list))
}

async fn create_store_user(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<CreateStoreUserPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access,
        "Seu perfil não tem permissão para criar usuários.",
    )
    .await?;
    ensure_default_profiles(&state.db, claims.cliente_id).await;

    let nome = p.nome.trim();
    let username = p.username.trim().to_lowercase();
    if nome.is_empty() || username.len() < 3 {
        return Err(AppError::BadRequest(
            "Informe nome completo e login (mínimo 3 caracteres).".into(),
        ));
    }
    if p.password.trim().len() < 4 {
        return Err(AppError::BadRequest(
            "A senha deve ter pelo menos 4 caracteres.".into(),
        ));
    }

    let exists: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_user_cliente WHERE LOWER(username) = ?",
    )
    .bind(&username)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);
    if exists > 0 {
        return Err(AppError::BadRequest(
            "Este nome de login já está em uso. Escolha outro.".into(),
        ));
    }

    let plain_pwd = p.password.trim();
    let hash = md5_hex(plain_pwd);
    let role_str = if p.profile_id.is_some() { "operador" } else { "admin" };
    let kds_sector = match p.kds_sector.trim() {
        "cozinha" | "bebidas" | "categorias" => p.kds_sector.trim(),
        _ => "",
    };
    let kds_cats_json = serde_json::to_string(&p.kds_category_ids).unwrap_or_else(|_| "[]".into());

    let res = sqlx::query(
        r#"
        INSERT INTO deliv_user_cliente
            (cliente_id, nome, username, password, password_plain, role, profile_id, user_ativo, kds_sector, kds_category_ids)
        VALUES (?, ?, ?, ?, ?, ?, ?, 1, ?, ?)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(nome)
    .bind(&username)
    .bind(&hash)
    .bind(plain_pwd)
    .bind(role_str)
    .bind(p.profile_id)
    .bind(kds_sector)
    .bind(&kds_cats_json)
    .execute(&state.db)
    .await?;

    let new_id = res.last_insert_id() as i32;
    record_audit_log(
        &state.db,
        &claims,
        "acessos",
        "criar",
        new_id,
        nome,
        &format!("Usuário '{}' (login: {}) criado.", nome, username),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true, "id": new_id })))
}

async fn update_store_user(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<UpdateStoreUserPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access,
        "Seu perfil não tem permissão para editar usuários.",
    )
    .await?;
    ensure_access_tables(&state.db).await;

    let nome = p.nome.trim();
    let username = p.username.trim().to_lowercase();
    if nome.is_empty() || username.len() < 3 {
        return Err(AppError::BadRequest(
            "Informe nome e login válidos.".into(),
        ));
    }
    if id == claims.sub && p.ativo == 0 {
        return Err(AppError::BadRequest(
            "Você não pode desativar o seu próprio usuário logado.".into(),
        ));
    }

    let dup: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_user_cliente WHERE LOWER(username) = ? AND id != ?",
    )
    .bind(&username)
    .bind(id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);
    if dup > 0 {
        return Err(AppError::BadRequest(
            "Outro usuário já utiliza este login.".into(),
        ));
    }

    let kds_sector = match p.kds_sector.trim() {
        "cozinha" | "bebidas" | "categorias" => p.kds_sector.trim(),
        _ => "",
    };
    let kds_cats_json = serde_json::to_string(&p.kds_category_ids).unwrap_or_else(|_| "[]".into());
    let new_pwd = p.password.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(pwd) = new_pwd {
        if pwd.len() < 4 {
            return Err(AppError::BadRequest(
                "A nova senha deve ter pelo menos 4 caracteres.".into(),
            ));
        }
        let hash = md5_hex(pwd);
        sqlx::query(
            r#"
            UPDATE deliv_user_cliente
            SET nome = ?, username = ?, password = ?, password_plain = ?, profile_id = ?, user_ativo = ?,
                kds_sector = ?, kds_category_ids = ?
            WHERE id = ? AND cliente_id = ?
            "#,
        )
        .bind(nome)
        .bind(&username)
        .bind(&hash)
        .bind(pwd)
        .bind(p.profile_id)
        .bind(if p.ativo != 0 { 1 } else { 0 })
        .bind(kds_sector)
        .bind(&kds_cats_json)
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    } else {
        sqlx::query(
            r#"
            UPDATE deliv_user_cliente
            SET nome = ?, username = ?, profile_id = ?, user_ativo = ?,
                kds_sector = ?, kds_category_ids = ?
            WHERE id = ? AND cliente_id = ?
            "#,
        )
        .bind(nome)
        .bind(&username)
        .bind(p.profile_id)
        .bind(if p.ativo != 0 { 1 } else { 0 })
        .bind(kds_sector)
        .bind(&kds_cats_json)
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    }

    record_audit_log(
        &state.db,
        &claims,
        "acessos",
        "editar",
        id,
        nome,
        &format!(
            "Usuário '{}' ({}) atualizado ({}).",
            nome,
            username,
            if p.ativo != 0 { "ativo" } else { "inativo" }
        ),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_store_user(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access,
        "Seu perfil não tem permissão para excluir usuários.",
    )
    .await?;
    if id == claims.sub {
        return Err(AppError::BadRequest(
            "Você não pode excluir o usuário que está logado agora.".into(),
        ));
    }

    let uname: Option<String> = sqlx::query_scalar(
        "SELECT username FROM deliv_user_cliente WHERE id = ? AND cliente_id = ?",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    sqlx::query("DELETE FROM deliv_user_cliente WHERE id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

    record_audit_log(
        &state.db,
        &claims,
        "acessos",
        "excluir",
        id,
        uname.as_deref().unwrap_or("Usuário"),
        &format!("Usuário '{}' removido.", uname.as_deref().unwrap_or("")),
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= LOGS DE AUDITORIA =======================

#[derive(Deserialize)]
struct AuditLogQuery {
    module: Option<String>,
    q: Option<String>,
    limit: Option<i64>,
}

#[derive(FromRow)]
struct AuditLogRow {
    id: i64,
    user_id: i32,
    username: String,
    user_role: String,
    module: String,
    action: String,
    entity_id: String,
    entity_name: String,
    details: String,
    created_at: NaiveDateTime,
}

#[derive(Serialize)]
struct AuditLogDto {
    id: i64,
    user_id: i32,
    username: String,
    user_role: String,
    module: String,
    action: String,
    entity_id: String,
    entity_name: String,
    details: String,
    created_at: String,
}

async fn list_audit_logs(
    State(state): State<AppState>,
    claims: Claims,
    Query(q): Query<AuditLogQuery>,
) -> ApiResult<Json<Vec<AuditLogDto>>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.manage_access || perms.view_reports,
        "Seu perfil não tem permissão para visualizar os logs de auditoria.",
    )
    .await?;
    ensure_access_tables(&state.db).await;

    let limit = q.limit.unwrap_or(150).clamp(10, 500);
    let mod_filter = q
        .module
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_string);
    let search_q = q
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_lowercase()));

    let rows = sqlx::query_as::<_, AuditLogRow>(
        r#"
        SELECT id, user_id, username, user_role, module, action,
               entity_id, entity_name, details, created_at
        FROM deliv_audit_logs
        WHERE cliente_id = ?
          AND (? IS NULL OR module = ?)
          AND (? IS NULL OR LOWER(username) LIKE ? OR LOWER(entity_name) LIKE ? OR LOWER(details) LIKE ?)
        ORDER BY id DESC
        LIMIT ?
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&mod_filter)
    .bind(&mod_filter)
    .bind(&search_q)
    .bind(&search_q)
    .bind(&search_q)
    .bind(&search_q)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;

    let list = rows
        .into_iter()
        .map(|r| AuditLogDto {
            id: r.id,
            user_id: r.user_id,
            username: r.username,
            user_role: r.user_role,
            module: r.module,
            action: r.action,
            entity_id: r.entity_id,
            entity_name: r.entity_name,
            details: r.details,
            created_at: r.created_at.format("%d/%m/%Y %H:%M:%S").to_string(),
        })
        .collect();

    Ok(Json(list))
}
