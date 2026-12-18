use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    routing::{get, patch, post, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

use crate::{
    auth::Claims,
    error::{ApiResult, AppError},
    routes::access::{record_audit_log, require_permission},
    state::AppState,
};

fn fmt_brl_audit(cents: i32) -> String {
    format!("R$ {:.2}", cents as f64 / 100.0).replace('.', ",")
}

pub fn router() -> Router<AppState> {
    Router::new()
        // Categorias
        .route("/categories", get(list_categories).post(create_category))
        .route(
            "/categories/{id}",
            put(update_category).delete(delete_category),
        )
        .route("/categories/{id}/toggle", patch(toggle_category))
        .route("/categories/{id}/priority", patch(update_category_priority))
        .route(
            "/categories/{id}/availability-all",
            patch(toggle_category_products),
        )
        // Subcategorias
        .route(
            "/subcategories",
            get(list_subcategories).post(create_subcategory),
        )
        .route(
            "/subcategories/{id}",
            put(update_subcategory).delete(delete_subcategory),
        )
        // Produtos
        .route("/products", get(list_products).post(create_product))
        .route("/products/upload-image", post(upload_product_image))
        .route("/products/batch-action", post(batch_product_action))
        .route("/products/{id}", put(update_product).delete(delete_product))
        .route("/products/{id}/availability", patch(toggle_availability))
        .route("/products/{id}/price", patch(update_product_price))
        .route("/products/{id}/promo", patch(update_product_promo))
        // Adicionais
        .route("/addons", get(list_addons).post(create_addon))
        .route("/addons/{id}", put(update_addon).delete(delete_addon))
        .route("/addons/{id}/status", patch(toggle_addon_status))
        // Grupos de Adicionais
        .route("/groups", get(list_groups).post(create_group))
        .route("/groups/{id}", put(update_group).delete(delete_group))
        // Combos
        .route("/combos", get(list_combos).post(create_combo))
        .route("/combos/{id}", put(update_combo).delete(delete_combo))
        .route("/combos/{id}/availability", patch(toggle_combo_availability))
}

// ======================= CATEGORIAS =======================

pub async fn ensure_category_config_table(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_categoria_config (
            cat_id INT PRIMARY KEY,
            cliente_id INT NOT NULL,
            display_mode VARCHAR(20) NOT NULL DEFAULT 'default',
            is_combo_cat TINYINT(1) NOT NULL DEFAULT 0,
            cat_emoji VARCHAR(16) NULL,
            cat_img VARCHAR(255) NULL,
            INDEX idx_cat_cfg_cliente (cliente_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_categoria_config ADD COLUMN IF NOT EXISTS cat_emoji VARCHAR(16) NULL",
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_categoria_config ADD COLUMN IF NOT EXISTS cat_img VARCHAR(255) NULL",
    )
    .execute(db)
    .await;
}

#[derive(FromRow, Serialize)]
struct CategoryDto {
    cat_id: i32,
    cat_descr: String,
    cat_disponivel: i32,
    cat_prioridade: i32,
    show_img: i32,
    display_mode: String,
    is_combo_cat: i32,
    cat_emoji: String,
    cat_img: String,
    prd_count: i64,
}

#[derive(Deserialize)]
struct CategoryPayload {
    cat_descr: String,
    cat_disponivel: Option<i32>,
    cat_prioridade: Option<i32>,
    show_img: Option<i32>,
    display_mode: Option<String>,
    is_combo_cat: Option<i32>,
    cat_emoji: Option<String>,
    cat_img: Option<String>,
}

#[derive(Deserialize)]
struct CategoryTogglePayload {
    cat_disponivel: Option<i32>,
    show_img: Option<i32>,
    display_mode: Option<String>,
    is_combo_cat: Option<i32>,
    cat_emoji: Option<String>,
    cat_img: Option<String>,
}

async fn list_categories(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<CategoryDto>>> {
    ensure_category_config_table(&state.db).await;
    let rows = sqlx::query_as::<_, CategoryDto>(
        r#"
        SELECT c.cat_id,
               c.cat_descr,
               CAST(c.cat_disponivel AS SIGNED) AS cat_disponivel,
               CAST(c.cat_prioridade AS SIGNED) AS cat_prioridade,
               CAST(COALESCE(c.show_img, 1) AS SIGNED) AS show_img,
               COALESCE(cfg.display_mode, 'default') AS display_mode,
               CAST(COALESCE(cfg.is_combo_cat, 0) AS SIGNED) AS is_combo_cat,
               COALESCE(cfg.cat_emoji, '') AS cat_emoji,
               COALESCE(cfg.cat_img, '') AS cat_img,
               COUNT(p.prd_id) AS prd_count
        FROM deliv_categorias AS c
        LEFT JOIN deliv_categoria_config AS cfg ON cfg.cat_id = c.cat_id
        LEFT JOIN deliv_produtos AS p
          ON p.prd_categoria = c.cat_id AND p.cliente_id = c.cliente_id AND p.visible = 1
        WHERE c.cliente_id = ?
        GROUP BY c.cat_id, c.cat_descr, c.cat_disponivel, c.cat_prioridade, c.show_img, cfg.display_mode, cfg.is_combo_cat, cfg.cat_emoji, cfg.cat_img
        ORDER BY c.cat_prioridade DESC, c.cat_descr ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn create_category(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<CategoryPayload>,
) -> ApiResult<Json<CategoryDto>> {
    ensure_category_config_table(&state.db).await;
    let descr = payload.cat_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome da categoria obrigatório".into()));
    }
    let disp = payload.cat_disponivel.unwrap_or(1);
    let prio = payload.cat_prioridade.unwrap_or(0);
    let show_img = payload.show_img.unwrap_or(1);
    let display_mode = match payload.display_mode.as_deref() {
        Some("carousel") => "carousel".to_string(),
        _ => "default".to_string(),
    };
    let is_combo_cat = if payload.is_combo_cat.unwrap_or(0) == 1 { 1 } else { 0 };
    let cat_emoji = payload.cat_emoji.as_deref().unwrap_or("").trim().to_string();
    let cat_img = payload.cat_img.as_deref().unwrap_or("").trim().to_string();

    let res = sqlx::query(
        "INSERT INTO deliv_categorias (cliente_id, cat_descr, cat_disponivel, cat_prioridade, show_img) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(descr)
    .bind(disp)
    .bind(prio)
    .bind(show_img)
    .execute(&state.db)
    .await?;

    let new_cat_id = res.last_insert_id() as i32;
    let _ = sqlx::query(
        "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat, cat_emoji, cat_img) VALUES (?, ?, ?, ?, ?, ?) ON DUPLICATE KEY UPDATE display_mode = VALUES(display_mode), is_combo_cat = VALUES(is_combo_cat), cat_emoji = VALUES(cat_emoji), cat_img = VALUES(cat_img)",
    )
    .bind(new_cat_id)
    .bind(claims.cliente_id)
    .bind(&display_mode)
    .bind(is_combo_cat)
    .bind(&cat_emoji)
    .bind(&cat_img)
    .execute(&state.db)
    .await;

    Ok(Json(CategoryDto {
        cat_id: new_cat_id,
        cat_descr: descr.to_string(),
        cat_disponivel: disp,
        cat_prioridade: prio,
        show_img,
        display_mode,
        is_combo_cat,
        cat_emoji,
        cat_img,
        prd_count: 0,
    }))
}

async fn update_category(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<CategoryPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_category_config_table(&state.db).await;
    let descr = payload.cat_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome da categoria obrigatório".into()));
    }
    let res = sqlx::query(
        "UPDATE deliv_categorias SET cat_descr = ?, cat_disponivel = ?, cat_prioridade = ?, show_img = ? WHERE cat_id = ? AND cliente_id = ?",
    )
    .bind(descr)
    .bind(payload.cat_disponivel.unwrap_or(1))
    .bind(payload.cat_prioridade.unwrap_or(0))
    .bind(payload.show_img.unwrap_or(1))
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Categoria não encontrada".into()));
    }
    if payload.display_mode.is_some() || payload.is_combo_cat.is_some() {
        let mode = match payload.display_mode.as_deref() {
            Some("carousel") => "carousel",
            _ => "default",
        };
        let is_combo = if payload.is_combo_cat.unwrap_or(0) == 1 { 1 } else { 0 };
        let _ = sqlx::query(
            "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat) VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE display_mode = VALUES(display_mode), is_combo_cat = VALUES(is_combo_cat)",
        )
        .bind(id)
        .bind(claims.cliente_id)
        .bind(mode)
        .bind(is_combo)
        .execute(&state.db)
        .await;
    }
    if let Some(ref img) = payload.cat_img {
        let clean = img.trim();
        let _ = sqlx::query(
            "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat, cat_img) VALUES (?, ?, 'default', 0, ?) ON DUPLICATE KEY UPDATE cat_img = VALUES(cat_img)",
        )
        .bind(id)
        .bind(claims.cliente_id)
        .bind(clean)
        .execute(&state.db)
        .await;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn toggle_category(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<CategoryTogglePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_category_config_table(&state.db).await;
    if let Some(disp) = payload.cat_disponivel {
        sqlx::query(
            "UPDATE deliv_categorias SET cat_disponivel = ? WHERE cat_id = ? AND cliente_id = ?",
        )
        .bind(disp)
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    }
    if let Some(show_img) = payload.show_img {
        sqlx::query("UPDATE deliv_categorias SET show_img = ? WHERE cat_id = ? AND cliente_id = ?")
            .bind(show_img)
            .bind(id)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
    }
    if let Some(ref mode) = payload.display_mode {
        let clean = if mode == "carousel" { "carousel" } else { "default" };
        let _ = sqlx::query(
            "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat) VALUES (?, ?, ?, 0) ON DUPLICATE KEY UPDATE display_mode = VALUES(display_mode)",
        )
        .bind(id)
        .bind(claims.cliente_id)
        .bind(clean)
        .execute(&state.db)
        .await;
    }
    if let Some(is_combo) = payload.is_combo_cat {
        let val = if is_combo == 1 { 1 } else { 0 };
        let _ = sqlx::query(
            "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat) VALUES (?, ?, 'default', ?) ON DUPLICATE KEY UPDATE is_combo_cat = VALUES(is_combo_cat)",
        )
        .bind(id)
        .bind(claims.cliente_id)
        .bind(val)
        .execute(&state.db)
        .await;
    }
    if let Some(ref emoji) = payload.cat_emoji {
        let clean = emoji.trim();
        let _ = sqlx::query(
            "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat, cat_emoji) VALUES (?, ?, 'default', 0, ?) ON DUPLICATE KEY UPDATE cat_emoji = VALUES(cat_emoji)",
        )
        .bind(id)
        .bind(claims.cliente_id)
        .bind(clean)
        .execute(&state.db)
        .await;
    }
    if let Some(ref img) = payload.cat_img {
        let clean = img.trim();
        let _ = sqlx::query(
            "INSERT INTO deliv_categoria_config (cat_id, cliente_id, display_mode, is_combo_cat, cat_img) VALUES (?, ?, 'default', 0, ?) ON DUPLICATE KEY UPDATE cat_img = VALUES(cat_img)",
        )
        .bind(id)
        .bind(claims.cliente_id)
        .bind(clean)
        .execute(&state.db)
        .await;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct CategoryPriorityPayload {
    cat_prioridade: i32,
}

async fn update_category_priority(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<CategoryPriorityPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query(
        "UPDATE deliv_categorias SET cat_prioridade = ? WHERE cat_id = ? AND cliente_id = ?",
    )
    .bind(payload.cat_prioridade)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn toggle_category_products(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<AvailabilityPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = sqlx::query(
        "UPDATE deliv_produtos SET prd_disponivel = ? WHERE prd_categoria = ? AND cliente_id = ? AND visible = 1",
    )
    .bind(payload.prd_disponivel)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({
        "ok": true,
        "updated": res.rows_affected()
    })))
}

async fn delete_category(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM deliv_categorias WHERE cat_id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    sqlx::query(
        "UPDATE deliv_produtos SET prd_categoria = 0 WHERE cliente_id = ? AND prd_categoria = ?",
    )
    .bind(claims.cliente_id)
    .bind(id)
    .execute(&state.db)
    .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= SUBCATEGORIAS =======================

#[derive(FromRow, Serialize)]
struct SubcategoryDto {
    sub_id: i32,
    sub_descr: String,
    prd_count: i64,
}

#[derive(Deserialize)]
struct SubcategoryPayload {
    sub_descr: String,
}

async fn list_subcategories(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<SubcategoryDto>>> {
    let rows = sqlx::query_as::<_, SubcategoryDto>(
        r#"
        SELECT s.sub_id,
               s.sub_descr,
               COUNT(p.prd_id) AS prd_count
        FROM deliv_sub_categorias AS s
        LEFT JOIN deliv_produtos AS p
          ON p.prd_sub = s.sub_id AND p.cliente_id = s.cliente_id AND p.visible = 1
        WHERE s.cliente_id = ?
        GROUP BY s.sub_id, s.sub_descr
        ORDER BY s.sub_descr ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn create_subcategory(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<SubcategoryPayload>,
) -> ApiResult<Json<SubcategoryDto>> {
    let descr = payload.sub_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome da subcategoria obrigatório".into()));
    }
    let res = sqlx::query(
        "INSERT INTO deliv_sub_categorias (cliente_id, sub_descr) VALUES (?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(descr)
    .execute(&state.db)
    .await?;

    Ok(Json(SubcategoryDto {
        sub_id: res.last_insert_id() as i32,
        sub_descr: descr.to_string(),
        prd_count: 0,
    }))
}

async fn update_subcategory(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<SubcategoryPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let descr = payload.sub_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome da subcategoria obrigatório".into()));
    }
    let res = sqlx::query(
        "UPDATE deliv_sub_categorias SET sub_descr = ? WHERE sub_id = ? AND cliente_id = ?",
    )
    .bind(descr)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Subcategoria não encontrada".into()));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_subcategory(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM deliv_sub_categorias WHERE sub_id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    sqlx::query("UPDATE deliv_produtos SET prd_sub = 0 WHERE cliente_id = ? AND prd_sub = ?")
        .bind(claims.cliente_id)
        .bind(id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= PRODUTOS =======================

pub async fn ensure_product_promo_table(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_produtos_promo (
            prd_id INT PRIMARY KEY,
            cliente_id INT NOT NULL,
            preco_promo_cents INT NOT NULL DEFAULT 0,
            INDEX idx_prd_promo_cliente (cliente_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

pub async fn ensure_product_config_table(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_produtos_config (
            prd_id INT PRIMARY KEY,
            cliente_id INT NOT NULL,
            tipo_produto VARCHAR(24) NOT NULL DEFAULT 'padrao',
            max_sabores INT NOT NULL DEFAULT 1,
            regra_preco_sabores VARCHAR(16) NOT NULL DEFAULT 'maior',
            qtd_step INT NOT NULL DEFAULT 1,
            qtd_min INT NOT NULL DEFAULT 1,
            unidade_label VARCHAR(255) NOT NULL DEFAULT '',
            exige_ponto_carne TINYINT(1) NOT NULL DEFAULT 0,
            config_json TEXT NULL,
            INDEX idx_prd_cfg_cliente (cliente_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
    let _ = sqlx::query(
        "ALTER TABLE deliv_produtos_config MODIFY COLUMN unidade_label VARCHAR(255) NOT NULL DEFAULT ''",
    )
    .execute(db)
    .await;
}

struct ProductConfigInput {
    tipo_produto: Option<String>,
    max_sabores: Option<i32>,
    regra_preco_sabores: Option<String>,
    qtd_step: Option<i32>,
    qtd_min: Option<i32>,
    unidade_label: Option<String>,
    exige_ponto_carne: Option<i32>,
    config_json: Option<String>,
}

async fn save_product_config(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    prd_id: i32,
    payload: ProductConfigInput,
) {
    let has_any = payload.tipo_produto.is_some()
        || payload.max_sabores.is_some()
        || payload.regra_preco_sabores.is_some()
        || payload.qtd_step.is_some()
        || payload.qtd_min.is_some()
        || payload.unidade_label.is_some()
        || payload.exige_ponto_carne.is_some()
        || payload.config_json.is_some();
    if !has_any {
        return;
    }
    ensure_product_config_table(db).await;
    let tipo = match payload.tipo_produto.as_deref() {
        Some("pizza") => "pizza",
        Some("burger") => "burger",
        Some("sushi") => "sushi",
        Some("acai") => "acai",
        Some("sorvete") => "sorvete",
        Some("prato") => "prato",
        Some("bebida") => "bebida",
        _ => "padrao",
    };
    let max_sabores = payload.max_sabores.unwrap_or(1).clamp(1, 4);
    let regra_preco = match payload.regra_preco_sabores.as_deref() {
        Some("media") => "media",
        _ => "maior",
    };
    let qtd_step = payload.qtd_step.unwrap_or(1).clamp(1, 50);
    let qtd_min = payload.qtd_min.unwrap_or(qtd_step).max(qtd_step).min(200);
    let unidade_label: String = payload
        .unidade_label
        .as_deref()
        .unwrap_or("")
        .trim()
        .chars()
        .take(250)
        .collect();
    let exige_ponto = if payload.exige_ponto_carne.unwrap_or(0) == 1 { 1 } else { 0 };
    let config_json = payload.config_json.clone().unwrap_or_default();

    if let Err(err) = sqlx::query(
        r#"
        INSERT INTO deliv_produtos_config
            (prd_id, cliente_id, tipo_produto, max_sabores, regra_preco_sabores,
             qtd_step, qtd_min, unidade_label, exige_ponto_carne, config_json)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            tipo_produto = VALUES(tipo_produto),
            max_sabores = VALUES(max_sabores),
            regra_preco_sabores = VALUES(regra_preco_sabores),
            qtd_step = VALUES(qtd_step),
            qtd_min = VALUES(qtd_min),
            unidade_label = VALUES(unidade_label),
            exige_ponto_carne = VALUES(exige_ponto_carne),
            config_json = VALUES(config_json)
        "#,
    )
    .bind(prd_id)
    .bind(cliente_id)
    .bind(tipo)
    .bind(max_sabores)
    .bind(regra_preco)
    .bind(qtd_step)
    .bind(qtd_min)
    .bind(&unidade_label)
    .bind(exige_ponto)
    .bind(&config_json)
    .execute(db)
    .await
    {
        tracing::error!("Falha ao salvar deliv_produtos_config para prd_id={}: {}", prd_id, err);
    }
}

async fn save_product_promo(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    prd_id: i32,
    prd_preco: i32,
    promo_cents: i32,
) {
    ensure_product_promo_table(db).await;
    if promo_cents > 0 && promo_cents < prd_preco {
        let _ = sqlx::query(
            "INSERT INTO deliv_produtos_promo (prd_id, cliente_id, preco_promo_cents) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE preco_promo_cents = VALUES(preco_promo_cents)",
        )
        .bind(prd_id)
        .bind(cliente_id)
        .bind(promo_cents)
        .execute(db)
        .await;
    } else {
        let _ = sqlx::query("DELETE FROM deliv_produtos_promo WHERE prd_id = ? AND cliente_id = ?")
            .bind(prd_id)
            .bind(cliente_id)
            .execute(db)
            .await;
    }
}

#[derive(FromRow)]
struct ProductRow {
    prd_id: i32,
    prd_codigo: i32,
    prd_descr: String,
    prd_obs: Option<String>,
    prd_preco: i32,
    prd_preco_promo: i32,
    prd_apartir: i32,
    prd_categoria: i32,
    prd_sub: i32,
    prd_adc_limit: i32,
    prd_adc_mult: i32,
    prd_img: Option<String>,
    prd_show_img: i32,
    prd_disponivel: i32,
    ifood_id: Option<String>,
    altera_peso: i32,
    peso_prd: i32,
    cat_descr: Option<String>,
    sub_descr: Option<String>,
    tipo_produto: String,
    max_sabores: i32,
    regra_preco_sabores: String,
    qtd_step: i32,
    qtd_min: i32,
    unidade_label: String,
    exige_ponto_carne: i32,
    config_json: String,
}

#[derive(Serialize)]
struct ProductDto {
    prd_id: i32,
    prd_codigo: i32,
    prd_descr: String,
    prd_obs: Option<String>,
    prd_preco: i32,
    prd_preco_promo: i32,
    prd_apartir: i32,
    prd_categoria: i32,
    prd_sub: i32,
    prd_adc_limit: i32,
    prd_adc_mult: i32,
    prd_img: Option<String>,
    prd_show_img: i32,
    prd_disponivel: i32,
    ifood_id: String,
    altera_peso: i32,
    peso_prd: i32,
    cat_descr: Option<String>,
    sub_descr: Option<String>,
    addon_ids: Vec<i32>,
    group_ids: Vec<i32>,
    tipo_produto: String,
    max_sabores: i32,
    regra_preco_sabores: String,
    qtd_step: i32,
    qtd_min: i32,
    unidade_label: String,
    exige_ponto_carne: i32,
    config_json: String,
}

#[derive(Deserialize)]
struct ProductPayload {
    prd_codigo: Option<i32>,
    prd_descr: String,
    prd_obs: Option<String>,
    prd_preco: i32,
    prd_preco_promo: Option<i32>,
    prd_apartir: Option<i32>,
    prd_categoria: i32,
    prd_sub: Option<i32>,
    prd_adc_limit: Option<i32>,
    prd_adc_mult: Option<i32>,
    prd_img: Option<String>,
    prd_show_img: Option<i32>,
    prd_disponivel: Option<i32>,
    ifood_id: Option<String>,
    altera_peso: Option<i32>,
    peso_prd: Option<i32>,
    addon_ids: Option<Vec<i32>>,
    group_ids: Option<Vec<i32>>,
    tipo_produto: Option<String>,
    max_sabores: Option<i32>,
    regra_preco_sabores: Option<String>,
    qtd_step: Option<i32>,
    qtd_min: Option<i32>,
    unidade_label: Option<String>,
    exige_ponto_carne: Option<i32>,
    config_json: Option<String>,
}

async fn list_products(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<ProductDto>>> {
    ensure_product_promo_table(&state.db).await;
    ensure_product_config_table(&state.db).await;
    let rows = sqlx::query_as::<_, ProductRow>(
        r#"
        SELECT p.prd_id,
               CAST(p.prd_codigo AS SIGNED) AS prd_codigo,
               p.prd_descr,
               p.prd_obs,
               CAST(p.prd_preco AS SIGNED) AS prd_preco,
               CAST(COALESCE(pr.preco_promo_cents, 0) AS SIGNED) AS prd_preco_promo,
               CAST(COALESCE(p.prd_apartir, 0) AS SIGNED) AS prd_apartir,
               CAST(p.prd_categoria AS SIGNED) AS prd_categoria,
               CAST(COALESCE(p.prd_sub, 0) AS SIGNED) AS prd_sub,
               CAST(COALESCE(p.prd_adc_limit, 0) AS SIGNED) AS prd_adc_limit,
               CAST(COALESCE(p.prd_adc_mult, 1) AS SIGNED) AS prd_adc_mult,
               p.prd_img,
               CAST(COALESCE(p.prd_show_img, 1) AS SIGNED) AS prd_show_img,
               CAST(p.prd_disponivel AS SIGNED) AS prd_disponivel,
               p.ifood_id,
               CAST(COALESCE(p.altera_peso, 0) AS SIGNED) AS altera_peso,
               CAST(COALESCE(p.peso_prd, 0) AS SIGNED) AS peso_prd,
               c.cat_descr,
               s.sub_descr,
               COALESCE(cfg.tipo_produto, 'padrao') AS tipo_produto,
               CAST(COALESCE(cfg.max_sabores, 1) AS SIGNED) AS max_sabores,
               COALESCE(cfg.regra_preco_sabores, 'maior') AS regra_preco_sabores,
               CAST(COALESCE(cfg.qtd_step, 1) AS SIGNED) AS qtd_step,
               CAST(COALESCE(cfg.qtd_min, 1) AS SIGNED) AS qtd_min,
               COALESCE(cfg.unidade_label, '') AS unidade_label,
               CAST(COALESCE(cfg.exige_ponto_carne, 0) AS SIGNED) AS exige_ponto_carne,
               COALESCE(cfg.config_json, '') AS config_json
        FROM deliv_produtos AS p
        LEFT JOIN deliv_produtos_promo AS pr ON pr.prd_id = p.prd_id AND pr.cliente_id = p.cliente_id
        LEFT JOIN deliv_produtos_config AS cfg ON cfg.prd_id = p.prd_id AND cfg.cliente_id = p.cliente_id
        LEFT JOIN deliv_categorias AS c ON c.cat_id = p.prd_categoria
        LEFT JOIN deliv_sub_categorias AS s ON s.sub_id = p.prd_sub
        WHERE p.cliente_id = ? AND p.visible = 1
        ORDER BY c.cat_prioridade DESC, p.prd_disponivel DESC, p.prd_descr ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let adc_links: Vec<(i32, i32)> = sqlx::query_as(
        "SELECT prd_id, prd_adc_id FROM deliv_adc_prd WHERE cliente_id = ?",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let grp_links: Vec<(i32, i32)> = sqlx::query_as(
        "SELECT prd_id, grp_id FROM deliv_grp_produtos WHERE cliente_id = ?",
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let mut adc_map: HashMap<i32, Vec<i32>> = HashMap::new();
    for (pid, aid) in adc_links {
        adc_map.entry(pid).or_default().push(aid);
    }

    let mut grp_map: HashMap<i32, Vec<i32>> = HashMap::new();
    for (pid, gid) in grp_links {
        grp_map.entry(pid).or_default().push(gid);
    }

    let list = rows
        .into_iter()
        .map(|r| {
            let addon_ids = adc_map.remove(&r.prd_id).unwrap_or_default();
            let group_ids = grp_map.remove(&r.prd_id).unwrap_or_default();
            ProductDto {
                prd_id: r.prd_id,
                prd_codigo: r.prd_codigo,
                prd_descr: r.prd_descr,
                prd_obs: r.prd_obs,
                prd_preco: r.prd_preco,
                prd_preco_promo: if r.prd_preco_promo > 0 && r.prd_preco_promo < r.prd_preco {
                    r.prd_preco_promo
                } else {
                    0
                },
                prd_apartir: r.prd_apartir,
                prd_categoria: r.prd_categoria,
                prd_sub: r.prd_sub,
                prd_adc_limit: r.prd_adc_limit,
                prd_adc_mult: r.prd_adc_mult,
                prd_img: r.prd_img,
                prd_show_img: r.prd_show_img,
                prd_disponivel: r.prd_disponivel,
                ifood_id: r.ifood_id.unwrap_or_default(),
                altera_peso: r.altera_peso,
                peso_prd: r.peso_prd,
                cat_descr: r.cat_descr,
                sub_descr: r.sub_descr,
                addon_ids,
                group_ids,
                tipo_produto: r.tipo_produto,
                max_sabores: r.max_sabores,
                regra_preco_sabores: r.regra_preco_sabores,
                qtd_step: r.qtd_step,
                qtd_min: r.qtd_min,
                unidade_label: r.unidade_label,
                exige_ponto_carne: r.exige_ponto_carne,
                config_json: r.config_json,
            }
        })
        .collect();

    Ok(Json(list))
}

async fn create_product(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<ProductPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |p| p.edit_products,
        "Seu perfil não tem permissão para cadastrar produtos.",
    )
    .await?;
    let descr = payload.prd_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome do produto obrigatório".into()));
    }
    let has_addons = payload
        .addon_ids
        .as_ref()
        .map(|a| if a.is_empty() { 0 } else { 1 })
        .unwrap_or(0);
    let has_groups = payload
        .group_ids
        .as_ref()
        .map(|g| if g.is_empty() { 0 } else { 1 })
        .unwrap_or(0);

    let res = sqlx::query(
        r#"
        INSERT INTO deliv_produtos
            (cliente_id, prd_codigo, prd_descr, prd_obs, prd_preco, prd_apartir,
             prd_categoria, prd_sub, prd_adicionais, prd_grp, prd_adc_limit, prd_adc_mult,
             prd_img, prd_show_img, prd_disponivel, ifood_id, altera_peso, peso_prd, visible)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(payload.prd_codigo.unwrap_or(0))
    .bind(descr)
    .bind(payload.prd_obs.unwrap_or_default())
    .bind(payload.prd_preco)
    .bind(payload.prd_apartir.unwrap_or(0))
    .bind(payload.prd_categoria)
    .bind(payload.prd_sub.unwrap_or(0))
    .bind(has_addons)
    .bind(has_groups)
    .bind(payload.prd_adc_limit.unwrap_or(0))
    .bind(payload.prd_adc_mult.unwrap_or(1))
    .bind(payload.prd_img.unwrap_or_default())
    .bind(payload.prd_show_img.unwrap_or(1))
    .bind(payload.prd_disponivel.unwrap_or(1))
    .bind(payload.ifood_id.unwrap_or_default().trim().to_string())
    .bind(payload.altera_peso.unwrap_or(0))
    .bind(payload.peso_prd.unwrap_or(0))
    .execute(&state.db)
    .await?;

    let prd_id = res.last_insert_id() as i32;

    if let Some(mut addon_ids) = payload.addon_ids {
        addon_ids.sort_unstable();
        addon_ids.dedup();
        for adc_id in addon_ids {
            sqlx::query(
                "INSERT INTO deliv_adc_prd (cliente_id, prd_id, prd_adc_id) VALUES (?, ?, ?)",
            )
            .bind(claims.cliente_id)
            .bind(prd_id)
            .bind(adc_id)
            .execute(&state.db)
            .await?;
        }
    }

    if let Some(mut group_ids) = payload.group_ids {
        group_ids.sort_unstable();
        group_ids.dedup();
        for grp_id in group_ids {
            sqlx::query(
                "INSERT INTO deliv_grp_produtos (cliente_id, grp_id, prd_id) VALUES (?, ?, ?)",
            )
            .bind(claims.cliente_id)
            .bind(grp_id)
            .bind(prd_id)
            .execute(&state.db)
            .await?;
        }
    }

    if let Some(promo) = payload.prd_preco_promo {
        save_product_promo(&state.db, claims.cliente_id, prd_id, payload.prd_preco, promo).await;
    }
    save_product_config(
        &state.db,
        claims.cliente_id,
        prd_id,
        ProductConfigInput {
            tipo_produto: payload.tipo_produto,
            max_sabores: payload.max_sabores,
            regra_preco_sabores: payload.regra_preco_sabores,
            qtd_step: payload.qtd_step,
            qtd_min: payload.qtd_min,
            unidade_label: payload.unidade_label,
            exige_ponto_carne: payload.exige_ponto_carne,
            config_json: payload.config_json,
        },
    )
    .await;

    record_audit_log(
        &state.db,
        &claims,
        "produtos",
        "criar",
        prd_id,
        descr,
        &format!("Produto criado com preço {}", fmt_brl_audit(payload.prd_preco)),
    )
    .await;

    Ok(Json(serde_json::json!({ "prd_id": prd_id })))
}

async fn update_product(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<ProductPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |p| p.edit_products,
        "Seu perfil não tem permissão para editar produtos.",
    )
    .await?;
    let descr = payload.prd_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome do produto obrigatório".into()));
    }
    let old_prod: Option<(String, i32)> = sqlx::query_as(
        "SELECT prd_descr, CAST(prd_preco AS SIGNED) FROM deliv_produtos WHERE prd_id = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;
    let old_price = old_prod.as_ref().map(|(_, p)| *p).unwrap_or(payload.prd_preco);
    let price_changed = old_price != payload.prd_preco;
    if price_changed {
        require_permission(
            &state.db,
            &claims,
            |p| p.edit_prices,
            "Seu perfil não tem permissão para alterar o preço de produtos.",
        )
        .await?;
    }
    let has_addons = payload
        .addon_ids
        .as_ref()
        .map(|a| if a.is_empty() { 0 } else { 1 })
        .unwrap_or(0);
    let has_groups = payload
        .group_ids
        .as_ref()
        .map(|g| if g.is_empty() { 0 } else { 1 })
        .unwrap_or(0);

    let res = sqlx::query(
        r#"
        UPDATE deliv_produtos
        SET prd_codigo = ?, prd_descr = ?, prd_obs = ?, prd_preco = ?, prd_apartir = ?,
            prd_categoria = ?, prd_sub = ?, prd_adicionais = ?, prd_grp = ?,
            prd_adc_limit = ?, prd_adc_mult = ?, prd_img = ?, prd_show_img = ?, prd_disponivel = ?,
            ifood_id = ?, altera_peso = ?, peso_prd = ?
        WHERE prd_id = ? AND cliente_id = ?
        "#,
    )
    .bind(payload.prd_codigo.unwrap_or(0))
    .bind(descr)
    .bind(payload.prd_obs.unwrap_or_default())
    .bind(payload.prd_preco)
    .bind(payload.prd_apartir.unwrap_or(0))
    .bind(payload.prd_categoria)
    .bind(payload.prd_sub.unwrap_or(0))
    .bind(has_addons)
    .bind(has_groups)
    .bind(payload.prd_adc_limit.unwrap_or(0))
    .bind(payload.prd_adc_mult.unwrap_or(1))
    .bind(payload.prd_img.unwrap_or_default())
    .bind(payload.prd_show_img.unwrap_or(1))
    .bind(payload.prd_disponivel.unwrap_or(1))
    .bind(payload.ifood_id.unwrap_or_default().trim().to_string())
    .bind(payload.altera_peso.unwrap_or(0))
    .bind(payload.peso_prd.unwrap_or(0))
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Produto não encontrado".into()));
    }

    if let Some(mut addon_ids) = payload.addon_ids {
        addon_ids.sort_unstable();
        addon_ids.dedup();
        sqlx::query("DELETE FROM deliv_adc_prd WHERE cliente_id = ? AND prd_id = ?")
            .bind(claims.cliente_id)
            .bind(id)
            .execute(&state.db)
            .await?;
        for adc_id in addon_ids {
            sqlx::query(
                "INSERT INTO deliv_adc_prd (cliente_id, prd_id, prd_adc_id) VALUES (?, ?, ?)",
            )
            .bind(claims.cliente_id)
            .bind(id)
            .bind(adc_id)
            .execute(&state.db)
            .await?;
        }
    }

    if let Some(mut group_ids) = payload.group_ids {
        group_ids.sort_unstable();
        group_ids.dedup();
        sqlx::query("DELETE FROM deliv_grp_produtos WHERE cliente_id = ? AND prd_id = ?")
            .bind(claims.cliente_id)
            .bind(id)
            .execute(&state.db)
            .await?;
        for grp_id in group_ids {
            sqlx::query(
                "INSERT INTO deliv_grp_produtos (cliente_id, grp_id, prd_id) VALUES (?, ?, ?)",
            )
            .bind(claims.cliente_id)
            .bind(grp_id)
            .bind(id)
            .execute(&state.db)
            .await?;
        }
    }

    if let Some(promo) = payload.prd_preco_promo {
        save_product_promo(&state.db, claims.cliente_id, id, payload.prd_preco, promo).await;
    }
    save_product_config(
        &state.db,
        claims.cliente_id,
        id,
        ProductConfigInput {
            tipo_produto: payload.tipo_produto,
            max_sabores: payload.max_sabores,
            regra_preco_sabores: payload.regra_preco_sabores,
            qtd_step: payload.qtd_step,
            qtd_min: payload.qtd_min,
            unidade_label: payload.unidade_label,
            exige_ponto_carne: payload.exige_ponto_carne,
            config_json: payload.config_json,
        },
    )
    .await;

    let audit_details = if price_changed {
        format!(
            "Preço alterado de {} para {}",
            fmt_brl_audit(old_price),
            fmt_brl_audit(payload.prd_preco)
        )
    } else {
        "Cadastro do produto atualizado".to_string()
    };
    record_audit_log(
        &state.db,
        &claims,
        "produtos",
        if price_changed { "alterar_preco" } else { "editar" },
        id,
        descr,
        &audit_details,
    )
    .await;

    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PromoPayload {
    prd_preco_promo: i32,
}

async fn update_product_promo(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<PromoPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |p| p.edit_prices,
        "Seu perfil não tem permissão para alterar preços promocionais.",
    )
    .await?;
    let row: Option<(String, i32)> = sqlx::query_as(
        "SELECT prd_descr, CAST(prd_preco AS SIGNED) FROM deliv_produtos WHERE prd_id = ? AND cliente_id = ? AND visible = 1 LIMIT 1",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;

    let (prd_name, base_price) =
        row.ok_or_else(|| AppError::NotFound("Produto não encontrado".into()))?;
    save_product_promo(&state.db, claims.cliente_id, id, base_price, payload.prd_preco_promo).await;
    record_audit_log(
        &state.db,
        &claims,
        "produtos",
        "alterar_preco",
        id,
        &prd_name,
        &format!(
            "Preço promocional atualizado para {}",
            fmt_brl_audit(payload.prd_preco_promo)
        ),
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct PricePayload {
    prd_preco: i32,
}

async fn update_product_price(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<PricePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |p| p.edit_prices,
        "Seu perfil não tem permissão para alterar o preço de produtos.",
    )
    .await?;
    if payload.prd_preco < 0 {
        return Err(AppError::BadRequest("Preço não pode ser negativo".into()));
    }
    let old_row: Option<(String, i32)> = sqlx::query_as(
        "SELECT prd_descr, CAST(prd_preco AS SIGNED) FROM deliv_produtos WHERE prd_id = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;
    let res = sqlx::query(
        "UPDATE deliv_produtos SET prd_preco = ? WHERE prd_id = ? AND cliente_id = ?",
    )
    .bind(payload.prd_preco)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Produto não encontrado".into()));
    }
    if let Some((prd_name, old_price)) = old_row {
        record_audit_log(
            &state.db,
            &claims,
            "produtos",
            "alterar_preco",
            id,
            &prd_name,
            &format!(
                "Preço alterado de {} para {}",
                fmt_brl_audit(old_price),
                fmt_brl_audit(payload.prd_preco)
            ),
        )
        .await;
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct BatchProductActionPayload {
    product_ids: Vec<i32>,
    action: String, // "activate" | "pause" | "move_category" | "adjust_price" | "attach_addon" | "attach_group"
    category_id: Option<i32>,
    percent: Option<f64>,
    delta_cents: Option<i32>,
    round_90: Option<bool>,
    addon_id: Option<i32>,
    group_id: Option<i32>,
}

async fn batch_product_action(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<BatchProductActionPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    if p.product_ids.is_empty() {
        return Err(AppError::BadRequest("Selecione ao menos um produto".into()));
    }

    let mut affected: u64 = 0;

    match p.action.as_str() {
        "activate" | "pause" => {
            let val = if p.action == "activate" { 1 } else { 0 };
            for pid in &p.product_ids {
                let res = sqlx::query(
                    "UPDATE deliv_produtos SET prd_disponivel = ? WHERE prd_id = ? AND cliente_id = ? AND visible = 1",
                )
                .bind(val)
                .bind(pid)
                .bind(claims.cliente_id)
                .execute(&state.db)
                .await?;
                affected += res.rows_affected();
            }
        }
        "move_category" => {
            let cat_id = p
                .category_id
                .ok_or_else(|| AppError::BadRequest("Categoria de destino obrigatória".into()))?;
            for pid in &p.product_ids {
                let res = sqlx::query(
                    "UPDATE deliv_produtos SET prd_categoria = ? WHERE prd_id = ? AND cliente_id = ? AND visible = 1",
                )
                .bind(cat_id)
                .bind(pid)
                .bind(claims.cliente_id)
                .execute(&state.db)
                .await?;
                affected += res.rows_affected();
            }
        }
        "adjust_price" => {
            let pct = p.percent.unwrap_or(0.0);
            let delta = p.delta_cents.unwrap_or(0);
            let round_90 = p.round_90.unwrap_or(false);
            for pid in &p.product_ids {
                let row: Option<(i32,)> = sqlx::query_as(
                    "SELECT CAST(prd_preco AS SIGNED) FROM deliv_produtos WHERE prd_id = ? AND cliente_id = ? AND visible = 1",
                )
                .bind(pid)
                .bind(claims.cliente_id)
                .fetch_optional(&state.db)
                .await?;
                if let Some((cur_price,)) = row {
                    let mut next = ((cur_price as f64) * (1.0 + pct / 100.0)).round() as i32 + delta;
                    if next < 0 {
                        next = 0;
                    }
                    if round_90 && next > 0 {
                        let reais = next / 100;
                        next = reais * 100 + 90;
                    }
                    let res = sqlx::query(
                        "UPDATE deliv_produtos SET prd_preco = ? WHERE prd_id = ? AND cliente_id = ?",
                    )
                    .bind(next)
                    .bind(pid)
                    .bind(claims.cliente_id)
                    .execute(&state.db)
                    .await?;
                    affected += res.rows_affected();
                }
            }
        }
        "attach_addon" => {
            let adc_id = p
                .addon_id
                .ok_or_else(|| AppError::BadRequest("Adicional obrigatório".into()))?;
            for pid in &p.product_ids {
                let exists: Option<(i32,)> = sqlx::query_as(
                    "SELECT id FROM deliv_adc_prd WHERE cliente_id = ? AND prd_id = ? AND prd_adc_id = ? LIMIT 1",
                )
                .bind(claims.cliente_id)
                .bind(pid)
                .bind(adc_id)
                .fetch_optional(&state.db)
                .await?;
                if exists.is_none() {
                    sqlx::query(
                        "INSERT INTO deliv_adc_prd (cliente_id, prd_id, prd_adc_id) VALUES (?, ?, ?)",
                    )
                    .bind(claims.cliente_id)
                    .bind(pid)
                    .bind(adc_id)
                    .execute(&state.db)
                    .await?;
                    sqlx::query(
                        "UPDATE deliv_produtos SET prd_adicionais = 1 WHERE prd_id = ? AND cliente_id = ?",
                    )
                    .bind(pid)
                    .bind(claims.cliente_id)
                    .execute(&state.db)
                    .await?;
                    affected += 1;
                }
            }
        }
        "attach_group" => {
            let grp_id = p
                .group_id
                .ok_or_else(|| AppError::BadRequest("Grupo obrigatório".into()))?;
            for pid in &p.product_ids {
                let exists: Option<(i32,)> = sqlx::query_as(
                    "SELECT id FROM deliv_grp_produtos WHERE cliente_id = ? AND prd_id = ? AND grp_id = ? LIMIT 1",
                )
                .bind(claims.cliente_id)
                .bind(pid)
                .bind(grp_id)
                .fetch_optional(&state.db)
                .await?;
                if exists.is_none() {
                    sqlx::query(
                        "INSERT INTO deliv_grp_produtos (cliente_id, grp_id, prd_id) VALUES (?, ?, ?)",
                    )
                    .bind(claims.cliente_id)
                    .bind(grp_id)
                    .bind(pid)
                    .execute(&state.db)
                    .await?;
                    sqlx::query(
                        "UPDATE deliv_produtos SET prd_grp = 1 WHERE prd_id = ? AND cliente_id = ?",
                    )
                    .bind(pid)
                    .bind(claims.cliente_id)
                    .execute(&state.db)
                    .await?;
                    affected += 1;
                }
            }
        }
        _ => return Err(AppError::BadRequest("Ação em lote inválida".into())),
    }

    Ok(Json(serde_json::json!({ "ok": true, "affected": affected })))
}

#[derive(Deserialize)]
struct AvailabilityPayload {
    prd_disponivel: i32,
}

async fn toggle_availability(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<AvailabilityPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = sqlx::query(
        "UPDATE deliv_produtos SET prd_disponivel = ? WHERE prd_id = ? AND cliente_id = ?",
    )
    .bind(payload.prd_disponivel)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Produto não encontrado".into()));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_product(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |p| p.edit_products,
        "Seu perfil não tem permissão para excluir produtos.",
    )
    .await?;
    let pname: Option<String> = sqlx::query_scalar(
        "SELECT prd_descr FROM deliv_produtos WHERE prd_id = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;
    sqlx::query("UPDATE deliv_produtos SET visible = 0 WHERE prd_id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    record_audit_log(
        &state.db,
        &claims,
        "produtos",
        "excluir",
        id,
        pname.as_deref().unwrap_or("Produto"),
        "Produto removido do cardápio",
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

#[derive(Deserialize)]
struct ProductImagePayload {
    data_url: String,
}

async fn upload_product_image(
    claims: Claims,
    Json(p): Json<ProductImagePayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let (header, b64) = p
        .data_url
        .split_once(',')
        .ok_or_else(|| AppError::BadRequest("Formato de imagem inválido".into()))?;
    let ext = if header.contains("png") {
        "png"
    } else if header.contains("webp") {
        "webp"
    } else {
        "jpg"
    };
    let bytes = decode_base64(b64)?;
    if bytes.len() > 5 * 1024 * 1024 {
        return Err(AppError::BadRequest("Imagem maior que 5MB".into()));
    }

    std::fs::create_dir_all("uploads")
        .map_err(|e| AppError::Internal(format!("Erro ao criar pasta uploads: {e}")))?;

    let ts = chrono::Utc::now().timestamp_millis();
    let filename = format!("prd_{}_{}.{}", claims.cliente_id, ts, ext);
    let filepath = format!("uploads/{}", filename);
    std::fs::write(&filepath, &bytes)
        .map_err(|e| AppError::Internal(format!("Erro ao salvar imagem: {e}")))?;

    Ok(Json(serde_json::json!({
        "ok": true,
        "url": format!("/uploads/{}", filename)
    })))
}

// ======================= ADICIONAIS =======================

#[derive(FromRow, Serialize)]
struct AddonDto {
    adc_id: i32,
    adc_cod: i32,
    adc_descr: String,
    adc_detalhes: Option<String>,
    adc_valor: i32,
    adc_comentario: Option<String>,
    adc_is_ativo: i32,
    ifood_id: Option<String>,
    prd_count: i64,
}

#[derive(Deserialize)]
struct AddonPayload {
    adc_cod: Option<i32>,
    adc_descr: String,
    adc_detalhes: Option<String>,
    adc_valor: i32,
    adc_comentario: Option<String>,
    adc_is_ativo: Option<i32>,
    ifood_id: Option<String>,
}

#[derive(Deserialize)]
struct AddonStatusPayload {
    adc_is_ativo: i32,
}

async fn list_addons(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<AddonDto>>> {
    let rows = sqlx::query_as::<_, AddonDto>(
        r#"
        SELECT a.adc_id,
               CAST(COALESCE(a.adc_cod, 0) AS SIGNED) AS adc_cod,
               a.adc_descr,
               a.adc_detalhes,
               CAST(a.adc_valor AS SIGNED) AS adc_valor,
               a.adc_comentario,
               CAST(a.adc_is_ativo AS SIGNED) AS adc_is_ativo,
               a.ifood_id,
               COUNT(DISTINCT ap.prd_id) AS prd_count
        FROM deliv_adicionais AS a
        LEFT JOIN deliv_adc_prd AS ap
          ON ap.prd_adc_id = a.adc_id AND ap.cliente_id = a.cliente_id
        WHERE a.cliente_id = ?
        GROUP BY a.adc_id, a.adc_cod, a.adc_descr, a.adc_detalhes, a.adc_valor,
                 a.adc_comentario, a.adc_is_ativo, a.ifood_id
        ORDER BY a.adc_is_ativo DESC, a.adc_descr ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;
    Ok(Json(rows))
}

async fn create_addon(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<AddonPayload>,
) -> ApiResult<Json<AddonDto>> {
    let descr = payload.adc_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome do adicional obrigatório".into()));
    }
    let cod = payload.adc_cod.unwrap_or(0);
    let detalhes = payload.adc_detalhes.unwrap_or_default();
    let comentario = payload.adc_comentario.unwrap_or_default();
    let ativo = payload.adc_is_ativo.unwrap_or(1);
    let ifood_id = payload.ifood_id.unwrap_or_default().trim().to_string();

    let res = sqlx::query(
        r#"
        INSERT INTO deliv_adicionais
            (cliente_id, adc_cod, adc_descr, adc_detalhes, adc_valor, adc_comentario, adc_is_ativo, ifood_id)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(cod)
    .bind(descr)
    .bind(&detalhes)
    .bind(payload.adc_valor)
    .bind(&comentario)
    .bind(ativo)
    .bind(&ifood_id)
    .execute(&state.db)
    .await?;

    Ok(Json(AddonDto {
        adc_id: res.last_insert_id() as i32,
        adc_cod: cod,
        adc_descr: descr.to_string(),
        adc_detalhes: Some(detalhes),
        adc_valor: payload.adc_valor,
        adc_comentario: Some(comentario),
        adc_is_ativo: ativo,
        ifood_id: Some(ifood_id),
        prd_count: 0,
    }))
}

async fn update_addon(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<AddonPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let descr = payload.adc_descr.trim();
    if descr.is_empty() {
        return Err(AppError::BadRequest("Nome do adicional obrigatório".into()));
    }
    let res = sqlx::query(
        r#"
        UPDATE deliv_adicionais
        SET adc_cod = ?, adc_descr = ?, adc_detalhes = ?, adc_valor = ?,
            adc_comentario = ?, adc_is_ativo = ?, ifood_id = ?
        WHERE adc_id = ? AND cliente_id = ?
        "#,
    )
    .bind(payload.adc_cod.unwrap_or(0))
    .bind(descr)
    .bind(payload.adc_detalhes.unwrap_or_default())
    .bind(payload.adc_valor)
    .bind(payload.adc_comentario.unwrap_or_default())
    .bind(payload.adc_is_ativo.unwrap_or(1))
    .bind(payload.ifood_id.unwrap_or_default().trim().to_string())
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Adicional não encontrado".into()));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn toggle_addon_status(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<AddonStatusPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let res = sqlx::query(
        "UPDATE deliv_adicionais SET adc_is_ativo = ? WHERE adc_id = ? AND cliente_id = ?",
    )
    .bind(payload.adc_is_ativo)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Adicional não encontrado".into()));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_addon(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM deliv_adicionais WHERE adc_id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM deliv_adc_prd WHERE prd_adc_id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;

    // Limpa ID órfão de deliv_grupos.adc_id (CSV)
    let grps: Vec<(i32, Option<String>)> =
        sqlx::query_as("SELECT grp_id, adc_id FROM deliv_grupos WHERE cliente_id = ?")
            .bind(claims.cliente_id)
            .fetch_all(&state.db)
            .await?;
    for (grp_id, raw) in grps {
        let ids = parse_csv_ids(raw);
        if ids.contains(&id) {
            let cleaned: Vec<i32> = ids.into_iter().filter(|x| *x != id).collect();
            let csv = join_csv_ids(&cleaned);
            sqlx::query("UPDATE deliv_grupos SET adc_id = ? WHERE grp_id = ? AND cliente_id = ?")
                .bind(&csv)
                .bind(grp_id)
                .bind(claims.cliente_id)
                .execute(&state.db)
                .await?;
        }
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= GRUPOS DE ADICIONAIS =======================

#[derive(FromRow)]
struct GroupRow {
    grp_id: i32,
    grp_titulo: String,
    grp_identificador: Option<String>,
    adc_id: Option<String>,
    #[sqlx(rename = "isQtd")]
    is_qtd: i32,
    #[sqlx(rename = "minQtd")]
    min_qtd: i32,
    prd_count: i64,
}

#[derive(Serialize)]
struct GroupDto {
    grp_id: i32,
    grp_titulo: String,
    grp_identificador: String,
    addon_ids: Vec<i32>,
    is_qtd: i32,
    min_qtd: i32,
    prd_count: i64,
}

#[derive(Deserialize)]
struct GroupPayload {
    grp_titulo: String,
    grp_identificador: Option<String>,
    addon_ids: Vec<i32>,
    is_qtd: Option<i32>,
    min_qtd: Option<i32>,
}

fn parse_csv_ids(raw: Option<String>) -> Vec<i32> {
    raw.unwrap_or_default()
        .split(',')
        .filter_map(|s| s.trim().parse::<i32>().ok())
        .collect()
}

fn join_csv_ids(ids: &[i32]) -> String {
    ids.iter()
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

async fn list_groups(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<GroupDto>>> {
    let rows = sqlx::query_as::<_, GroupRow>(
        r#"
        SELECT g.grp_id,
               g.grp_titulo,
               g.grp_identificador,
               g.adc_id,
               CAST(COALESCE(g.isQtd, 0) AS SIGNED) AS isQtd,
               CAST(COALESCE(g.minQtd, 0) AS SIGNED) AS minQtd,
               COUNT(DISTINCT gp.prd_id) AS prd_count
        FROM deliv_grupos AS g
        LEFT JOIN deliv_grp_produtos AS gp
          ON gp.grp_id = g.grp_id AND gp.cliente_id = g.cliente_id
        WHERE g.cliente_id = ?
        GROUP BY g.grp_id, g.grp_titulo, g.grp_identificador, g.adc_id, g.isQtd, g.minQtd
        ORDER BY g.grp_titulo ASC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let list = rows
        .into_iter()
        .map(|r| GroupDto {
            grp_id: r.grp_id,
            grp_titulo: r.grp_titulo,
            grp_identificador: r.grp_identificador.unwrap_or_default(),
            addon_ids: parse_csv_ids(r.adc_id),
            is_qtd: r.is_qtd,
            min_qtd: r.min_qtd,
            prd_count: r.prd_count,
        })
        .collect();

    Ok(Json(list))
}

async fn create_group(
    State(state): State<AppState>,
    claims: Claims,
    Json(payload): Json<GroupPayload>,
) -> ApiResult<Json<GroupDto>> {
    let titulo = payload.grp_titulo.trim();
    if titulo.is_empty() {
        return Err(AppError::BadRequest("Título do grupo obrigatório".into()));
    }
    let ident = payload.grp_identificador.unwrap_or_default().trim().to_string();
    let csv = join_csv_ids(&payload.addon_ids);
    let is_qtd = payload.is_qtd.unwrap_or(0);
    let min_qtd = payload.min_qtd.unwrap_or(0);

    let res = sqlx::query(
        r#"
        INSERT INTO deliv_grupos (cliente_id, grp_titulo, grp_identificador, adc_id, isQtd, minQtd)
        VALUES (?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(titulo)
    .bind(&ident)
    .bind(&csv)
    .bind(is_qtd)
    .bind(min_qtd)
    .execute(&state.db)
    .await?;

    Ok(Json(GroupDto {
        grp_id: res.last_insert_id() as i32,
        grp_titulo: titulo.to_string(),
        grp_identificador: ident,
        addon_ids: payload.addon_ids,
        is_qtd,
        min_qtd,
        prd_count: 0,
    }))
}

async fn update_group(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(payload): Json<GroupPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    let titulo = payload.grp_titulo.trim();
    if titulo.is_empty() {
        return Err(AppError::BadRequest("Título do grupo obrigatório".into()));
    }
    let ident = payload.grp_identificador.unwrap_or_default().trim().to_string();
    let csv = join_csv_ids(&payload.addon_ids);

    let res = sqlx::query(
        r#"
        UPDATE deliv_grupos
        SET grp_titulo = ?, grp_identificador = ?, adc_id = ?, isQtd = ?, minQtd = ?
        WHERE grp_id = ? AND cliente_id = ?
        "#,
    )
    .bind(titulo)
    .bind(&ident)
    .bind(&csv)
    .bind(payload.is_qtd.unwrap_or(0))
    .bind(payload.min_qtd.unwrap_or(0))
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Grupo não encontrado".into()));
    }
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_group(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    sqlx::query("DELETE FROM deliv_grupos WHERE grp_id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM deliv_grp_produtos WHERE grp_id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= COMBOS =======================

#[derive(Serialize, Clone)]
pub struct ComboItemDto {
    pub prd_id: i32,
    pub prd_descr: String,
    pub prd_preco: i32,
    pub prd_img: Option<String>,
    pub qtd: i32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ComboGroupOptionDto {
    #[serde(default)]
    pub prd_id: i32,
    pub nome: String,
    #[serde(default)]
    pub extra_cents: i32,
    #[serde(default)]
    pub max_qtd: i32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ComboGroupDto {
    pub id: String,
    #[serde(default)]
    pub kind: String,
    pub titulo: String,
    #[serde(default)]
    pub min_qtd: i32,
    #[serde(default = "default_one")]
    pub max_qtd: i32,
    #[serde(default = "default_one")]
    pub step_qtd: i32,
    #[serde(default)]
    pub unit_label: String,
    #[serde(default)]
    pub fraction_mode: bool,
    #[serde(default)]
    pub allow_repeat: bool,
    #[serde(default)]
    pub options: Vec<ComboGroupOptionDto>,
}

fn default_one() -> i32 {
    1
}

#[derive(Serialize, Deserialize, Default)]
struct ComboStoredConfig {
    #[serde(default)]
    combo_tipo: String,
    #[serde(default)]
    groups: Vec<ComboGroupDto>,
}

#[derive(Serialize, Clone)]
pub struct ComboDto {
    pub id: i32,
    pub categoria_id: i32,
    pub nome: String,
    pub descricao: String,
    pub img: String,
    pub preco_cents: i32,
    pub preco_original_cents: i32,
    pub disponivel: bool,
    pub prioridade: i32,
    pub combo_tipo: String,
    pub items: Vec<ComboItemDto>,
    pub groups: Vec<ComboGroupDto>,
}

#[derive(FromRow)]
struct ComboRow {
    id: i32,
    categoria_id: i32,
    nome: String,
    descricao: Option<String>,
    img: Option<String>,
    preco_cents: i32,
    disponivel: i32,
    prioridade: i32,
    config_json: Option<String>,
}

#[derive(FromRow)]
struct ComboItemJoinRow {
    combo_id: i32,
    prd_id: i32,
    prd_descr: String,
    prd_preco: i32,
    prd_img: Option<String>,
    qtd: i32,
}

#[derive(Deserialize)]
struct ComboItemInput {
    prd_id: i32,
    qtd: i32,
}

#[derive(Deserialize)]
struct SaveComboPayload {
    categoria_id: Option<i32>,
    nome: String,
    descricao: Option<String>,
    img: Option<String>,
    preco_cents: i32,
    disponivel: Option<bool>,
    prioridade: Option<i32>,
    combo_tipo: Option<String>,
    #[serde(default)]
    items: Vec<ComboItemInput>,
    #[serde(default)]
    groups: Vec<ComboGroupDto>,
}

#[derive(Deserialize)]
struct ToggleComboPayload {
    disponivel: bool,
}

pub async fn ensure_combos_tables(db: &sqlx::MySqlPool) {
    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_combos (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            nome VARCHAR(160) NOT NULL,
            descricao TEXT NULL,
            img VARCHAR(255) NULL,
            preco_cents INT NOT NULL DEFAULT 0,
            disponivel TINYINT(1) NOT NULL DEFAULT 1,
            prioridade INT NOT NULL DEFAULT 0,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            INDEX idx_combos_cliente (cliente_id, disponivel)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        "ALTER TABLE deliv_combos ADD COLUMN IF NOT EXISTS categoria_id INT NOT NULL DEFAULT 0",
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        "ALTER TABLE deliv_combos ADD COLUMN IF NOT EXISTS config_json TEXT NULL",
    )
    .execute(db)
    .await;

    let _ = sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_combo_itens (
            id INT AUTO_INCREMENT PRIMARY KEY,
            combo_id INT NOT NULL,
            prd_id INT NOT NULL,
            qtd INT NOT NULL DEFAULT 1,
            INDEX idx_combo_itens_combo (combo_id)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await;
}

pub async fn load_combos_for_client(
    db: &sqlx::MySqlPool,
    cliente_id: i32,
    only_active: bool,
) -> Vec<ComboDto> {
    ensure_combos_tables(db).await;

    let sql = if only_active {
        "SELECT id, CAST(COALESCE(categoria_id, 0) AS SIGNED) AS categoria_id, nome, descricao, img, CAST(preco_cents AS SIGNED) AS preco_cents, CAST(disponivel AS SIGNED) AS disponivel, CAST(prioridade AS SIGNED) AS prioridade, config_json FROM deliv_combos WHERE cliente_id = ? AND disponivel = 1 ORDER BY prioridade DESC, id DESC"
    } else {
        "SELECT id, CAST(COALESCE(categoria_id, 0) AS SIGNED) AS categoria_id, nome, descricao, img, CAST(preco_cents AS SIGNED) AS preco_cents, CAST(disponivel AS SIGNED) AS disponivel, CAST(prioridade AS SIGNED) AS prioridade, config_json FROM deliv_combos WHERE cliente_id = ? ORDER BY disponivel DESC, prioridade DESC, id DESC"
    };

    let rows = sqlx::query_as::<_, ComboRow>(sql)
        .bind(cliente_id)
        .fetch_all(db)
        .await
        .unwrap_or_default();

    if rows.is_empty() {
        return Vec::new();
    }

    let item_rows = sqlx::query_as::<_, ComboItemJoinRow>(
        r#"
        SELECT ci.combo_id,
               ci.prd_id,
               p.prd_descr,
               CAST(p.prd_preco AS SIGNED) AS prd_preco,
               p.prd_img,
               CAST(ci.qtd AS SIGNED) AS qtd
        FROM deliv_combo_itens AS ci
        JOIN deliv_combos AS c ON c.id = ci.combo_id
        JOIN deliv_produtos AS p ON p.prd_id = ci.prd_id AND p.cliente_id = c.cliente_id
        WHERE c.cliente_id = ? AND p.visible = 1
        ORDER BY ci.id ASC
        "#,
    )
    .bind(cliente_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    let mut by_combo: HashMap<i32, Vec<ComboItemDto>> = HashMap::new();
    for ir in item_rows {
        by_combo.entry(ir.combo_id).or_default().push(ComboItemDto {
            prd_id: ir.prd_id,
            prd_descr: ir.prd_descr,
            prd_preco: ir.prd_preco,
            prd_img: ir.prd_img,
            qtd: ir.qtd.max(1),
        });
    }

    rows.into_iter()
        .map(|r| {
            let items = by_combo.remove(&r.id).unwrap_or_default();
            let preco_original_cents: i32 = items.iter().map(|i| i.prd_preco * i.qtd).sum();
            let parsed_cfg: ComboStoredConfig = r
                .config_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            ComboDto {
                id: r.id,
                categoria_id: r.categoria_id,
                nome: r.nome,
                descricao: r.descricao.unwrap_or_default(),
                img: r.img.unwrap_or_default(),
                preco_cents: r.preco_cents,
                preco_original_cents,
                disponivel: r.disponivel == 1,
                prioridade: r.prioridade,
                combo_tipo: if parsed_cfg.combo_tipo.is_empty() {
                    "padrao".to_string()
                } else {
                    parsed_cfg.combo_tipo
                },
                items,
                groups: parsed_cfg.groups,
            }
        })
        .collect()
}

async fn list_combos(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<ComboDto>>> {
    let combos = load_combos_for_client(&state.db, claims.cliente_id, false).await;
    Ok(Json(combos))
}

async fn create_combo(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SaveComboPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_combos_tables(&state.db).await;

    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(AppError::BadRequest("Informe o nome do combo".into()));
    }
    let has_priced_required_group = p.groups.iter().any(|g| {
        g.min_qtd > 0 && g.options.iter().any(|o| o.extra_cents > 0)
    });
    if p.preco_cents < 0 || (p.preco_cents == 0 && !has_priced_required_group) {
        return Err(AppError::BadRequest(
            "Informe um preço válido para o combo (ou defina os valores nos tamanhos)".into(),
        ));
    }
    let valid_items: Vec<&ComboItemInput> = p.items.iter().filter(|i| i.prd_id > 0 && i.qtd > 0).collect();
    let clean_groups: Vec<ComboGroupDto> = p
        .groups
        .into_iter()
        .filter(|g| !g.titulo.trim().is_empty() && !g.options.is_empty())
        .map(|mut g| {
            g.titulo = g.titulo.trim().to_string();
            g.step_qtd = g.step_qtd.clamp(1, 50);
            g.min_qtd = g.min_qtd.max(0);
            g.max_qtd = g.max_qtd.max(g.min_qtd.max(g.step_qtd));
            g.unit_label = g.unit_label.trim().to_string();
            g.options = g
                .options
                .into_iter()
                .filter(|o| !o.nome.trim().is_empty())
                .map(|mut o| {
                    o.nome = o.nome.trim().to_string();
                    o.extra_cents = o.extra_cents.max(0);
                    o
                })
                .collect();
            g
        })
        .filter(|g| !g.options.is_empty())
        .collect();

    if valid_items.is_empty() && clean_groups.is_empty() {
        return Err(AppError::BadRequest(
            "Adicione pelo menos 1 produto fixo ou 1 etapa de escolha ao combo".into(),
        ));
    }

    let cfg_json = serde_json::to_string(&ComboStoredConfig {
        combo_tipo: p.combo_tipo.unwrap_or_else(|| "padrao".into()),
        groups: clean_groups,
    })
    .unwrap_or_else(|_| "{}".into());

    let res = sqlx::query(
        "INSERT INTO deliv_combos (cliente_id, categoria_id, nome, descricao, img, preco_cents, disponivel, prioridade, config_json) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(p.categoria_id.unwrap_or(0))
    .bind(nome)
    .bind(p.descricao.as_deref().unwrap_or("").trim())
    .bind(p.img.as_deref().unwrap_or("").trim())
    .bind(p.preco_cents)
    .bind(if p.disponivel.unwrap_or(true) { 1 } else { 0 })
    .bind(p.prioridade.unwrap_or(0))
    .bind(&cfg_json)
    .execute(&state.db)
    .await?;

    let combo_id = res.last_insert_id() as i32;
    for item in valid_items {
        sqlx::query("INSERT INTO deliv_combo_itens (combo_id, prd_id, qtd) VALUES (?, ?, ?)")
            .bind(combo_id)
            .bind(item.prd_id)
            .bind(item.qtd)
            .execute(&state.db)
            .await?;
    }

    Ok(Json(serde_json::json!({ "ok": true, "id": combo_id })))
}

async fn update_combo(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<SaveComboPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.edit_products,
        "Seu perfil não tem permissão para editar combos.",
    )
    .await?;
    ensure_combos_tables(&state.db).await;

    let old_combo_price: Option<i32> = sqlx::query_scalar(
        "SELECT CAST(preco_cents AS SIGNED) FROM deliv_combos WHERE id = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;
    if let Some(old_p) = old_combo_price {
        if old_p != p.preco_cents {
            require_permission(
                &state.db,
                &claims,
                |perms| perms.edit_prices,
                "Seu perfil não tem permissão para alterar o preço de combos.",
            )
            .await?;
            record_audit_log(
                &state.db,
                &claims,
                "combos",
                "alterar_preco",
                id,
                p.nome.trim(),
                &format!(
                    "Preço do combo alterado de {} para {}",
                    fmt_brl_audit(old_p),
                    fmt_brl_audit(p.preco_cents)
                ),
            )
            .await;
        } else {
            record_audit_log(
                &state.db,
                &claims,
                "combos",
                "editar",
                id,
                p.nome.trim(),
                "Combo atualizado",
            )
            .await;
        }
    }

    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(AppError::BadRequest("Informe o nome do combo".into()));
    }
    let has_priced_required_group = p.groups.iter().any(|g| {
        g.min_qtd > 0 && g.options.iter().any(|o| o.extra_cents > 0)
    });
    if p.preco_cents < 0 || (p.preco_cents == 0 && !has_priced_required_group) {
        return Err(AppError::BadRequest(
            "Informe um preço válido para o combo (ou defina os valores nos tamanhos)".into(),
        ));
    }
    let valid_items: Vec<&ComboItemInput> = p.items.iter().filter(|i| i.prd_id > 0 && i.qtd > 0).collect();
    let clean_groups: Vec<ComboGroupDto> = p
        .groups
        .into_iter()
        .filter(|g| !g.titulo.trim().is_empty() && !g.options.is_empty())
        .map(|mut g| {
            g.titulo = g.titulo.trim().to_string();
            g.step_qtd = g.step_qtd.clamp(1, 50);
            g.min_qtd = g.min_qtd.max(0);
            g.max_qtd = g.max_qtd.max(g.min_qtd.max(g.step_qtd));
            g.unit_label = g.unit_label.trim().to_string();
            g.options = g
                .options
                .into_iter()
                .filter(|o| !o.nome.trim().is_empty())
                .map(|mut o| {
                    o.nome = o.nome.trim().to_string();
                    o.extra_cents = o.extra_cents.max(0);
                    o
                })
                .collect();
            g
        })
        .filter(|g| !g.options.is_empty())
        .collect();

    if valid_items.is_empty() && clean_groups.is_empty() {
        return Err(AppError::BadRequest(
            "Adicione pelo menos 1 produto fixo ou 1 etapa de escolha ao combo".into(),
        ));
    }

    let cfg_json = serde_json::to_string(&ComboStoredConfig {
        combo_tipo: p.combo_tipo.unwrap_or_else(|| "padrao".into()),
        groups: clean_groups,
    })
    .unwrap_or_else(|_| "{}".into());

    let res = sqlx::query(
        "UPDATE deliv_combos SET categoria_id = ?, nome = ?, descricao = ?, img = ?, preco_cents = ?, disponivel = ?, prioridade = ?, config_json = ? WHERE id = ? AND cliente_id = ?",
    )
    .bind(p.categoria_id.unwrap_or(0))
    .bind(nome)
    .bind(p.descricao.as_deref().unwrap_or("").trim())
    .bind(p.img.as_deref().unwrap_or("").trim())
    .bind(p.preco_cents)
    .bind(if p.disponivel.unwrap_or(true) { 1 } else { 0 })
    .bind(p.prioridade.unwrap_or(0))
    .bind(&cfg_json)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    if res.rows_affected() == 0 {
        return Err(AppError::NotFound("Combo não encontrado".into()));
    }

    sqlx::query("DELETE FROM deliv_combo_itens WHERE combo_id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;

    for item in valid_items {
        sqlx::query("INSERT INTO deliv_combo_itens (combo_id, prd_id, qtd) VALUES (?, ?, ?)")
            .bind(id)
            .bind(item.prd_id)
            .bind(item.qtd)
            .execute(&state.db)
            .await?;
    }

    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn toggle_combo_availability(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<ToggleComboPayload>,
) -> ApiResult<Json<serde_json::Value>> {
    ensure_combos_tables(&state.db).await;
    sqlx::query("UPDATE deliv_combos SET disponivel = ? WHERE id = ? AND cliente_id = ?")
        .bind(if p.disponivel { 1 } else { 0 })
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn delete_combo(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<serde_json::Value>> {
    require_permission(
        &state.db,
        &claims,
        |perms| perms.edit_products,
        "Seu perfil não tem permissão para excluir combos.",
    )
    .await?;
    ensure_combos_tables(&state.db).await;
    let cname: Option<String> = sqlx::query_scalar(
        "SELECT nome FROM deliv_combos WHERE id = ? AND cliente_id = ? LIMIT 1",
    )
    .bind(id)
    .bind(claims.cliente_id)
    .fetch_optional(&state.db)
    .await?;
    sqlx::query("DELETE FROM deliv_combo_itens WHERE combo_id = ?")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM deliv_combos WHERE id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    record_audit_log(
        &state.db,
        &claims,
        "combos",
        "excluir",
        id,
        cname.as_deref().unwrap_or("Combo"),
        "Combo removido",
    )
    .await;
    Ok(Json(serde_json::json!({ "ok": true })))
}

// ======================= BASE64 HELPER =======================

fn decode_base64(input: &str) -> ApiResult<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => return Err(AppError::BadRequest("Base64 inválido".into())),
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}
