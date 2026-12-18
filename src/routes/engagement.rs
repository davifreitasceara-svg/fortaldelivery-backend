use axum::{
    extract::{Path, State},
    routing::{get, put},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, MySqlPool};

use crate::{
    auth::Claims,
    error::{ApiResult, AppError},
    state::AppState,
};

pub fn admin_router() -> Router<AppState> {
    Router::new()
        .route("/brindes", get(list_gifts).post(create_gift))
        .route("/brindes/{id}", put(update_gift).delete(delete_gift))
        .route("/reviews", get(list_reviews))
}

pub fn public_router() -> Router<AppState> {
    Router::new().route(
        "/track/{rastreio}/review",
        get(get_order_review).post(submit_order_review),
    )
}

pub async fn ensure_engagement_tables(db: &MySqlPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_brindes (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            nome VARCHAR(180) NOT NULL,
            descricao VARCHAR(300) NOT NULL DEFAULT '',
            valor_minimo_cents INT NOT NULL DEFAULT 0,
            ativo TINYINT(1) NOT NULL DEFAULT 1,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            KEY idx_brindes_cliente (cliente_id, ativo)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_avaliacoes (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            pedido_num INT NOT NULL,
            pedido_sequencial INT NOT NULL DEFAULT 0,
            rastreio VARCHAR(64) NOT NULL,
            customer_name VARCHAR(150) NOT NULL DEFAULT 'Cliente',
            rating TINYINT NOT NULL,
            tags_json TEXT NULL,
            comment TEXT NULL,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE KEY uq_aval_pedido (cliente_id, pedido_num),
            KEY idx_aval_rastreio (rastreio)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    Ok(())
}

#[derive(FromRow, Serialize, Clone)]
pub struct PublicGiftDto {
    pub id: i32,
    pub nome: String,
    pub descricao: String,
    pub valor_minimo_cents: i32,
    pub ativo: bool,
}

#[derive(FromRow)]
struct GiftRow {
    id: i32,
    nome: String,
    descricao: String,
    valor_minimo_cents: i32,
    ativo: i8,
}

pub async fn list_active_gifts(db: &MySqlPool, cliente_id: i32) -> Vec<PublicGiftDto> {
    if ensure_engagement_tables(db).await.is_err() {
        return Vec::new();
    }
    let rows: Vec<GiftRow> = sqlx::query_as(
        r#"
        SELECT id, nome, descricao,
               CAST(valor_minimo_cents AS SIGNED) AS valor_minimo_cents,
               CAST(ativo AS SIGNED) AS ativo
        FROM deliv_brindes
        WHERE cliente_id = ? AND ativo = 1
        ORDER BY valor_minimo_cents ASC, id ASC
        "#,
    )
    .bind(cliente_id)
    .fetch_all(db)
    .await
    .unwrap_or_default();

    rows.into_iter()
        .map(|r| PublicGiftDto {
            id: r.id,
            nome: r.nome,
            descricao: r.descricao,
            valor_minimo_cents: r.valor_minimo_cents,
            ativo: r.ativo == 1,
        })
        .collect()
}

pub async fn get_store_rating_summary(db: &MySqlPool, cliente_id: i32) -> (f64, i64) {
    if ensure_engagement_tables(db).await.is_err() {
        return (0.0, 0);
    }
    let row: Option<(Option<f64>, i64)> = sqlx::query_as(
        "SELECT AVG(CAST(rating AS DOUBLE)), COUNT(*) FROM deliv_avaliacoes WHERE cliente_id = ?",
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    match row {
        Some((Some(avg), count)) if count > 0 => ((avg * 10.0).round() / 10.0, count),
        _ => (0.0, 0),
    }
}

async fn list_gifts(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Vec<PublicGiftDto>>> {
    ensure_engagement_tables(&state.db).await?;
    let rows: Vec<GiftRow> = sqlx::query_as(
        r#"
        SELECT id, nome, descricao,
               CAST(valor_minimo_cents AS SIGNED) AS valor_minimo_cents,
               CAST(ativo AS SIGNED) AS ativo
        FROM deliv_brindes
        WHERE cliente_id = ?
        ORDER BY valor_minimo_cents ASC, id DESC
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|r| PublicGiftDto {
                id: r.id,
                nome: r.nome,
                descricao: r.descricao,
                valor_minimo_cents: r.valor_minimo_cents,
                ativo: r.ativo == 1,
            })
            .collect(),
    ))
}

#[derive(Deserialize)]
struct SaveGiftPayload {
    nome: String,
    descricao: Option<String>,
    valor_minimo_cents: Option<i32>,
    ativo: Option<bool>,
}

async fn create_gift(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SaveGiftPayload>,
) -> ApiResult<Json<Value>> {
    ensure_engagement_tables(&state.db).await?;
    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(AppError::BadRequest("Informe o nome do brinde.".into()));
    }
    let descricao = p.descricao.as_deref().unwrap_or("").trim();
    let valor_min = p.valor_minimo_cents.unwrap_or(0).max(0);
    let ativo: i8 = if p.ativo.unwrap_or(true) { 1 } else { 0 };

    let res = sqlx::query(
        "INSERT INTO deliv_brindes (cliente_id, nome, descricao, valor_minimo_cents, ativo) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(claims.cliente_id)
    .bind(nome)
    .bind(descricao)
    .bind(valor_min)
    .bind(ativo)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({ "ok": true, "id": res.last_insert_id() })))
}

async fn update_gift(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
    Json(p): Json<SaveGiftPayload>,
) -> ApiResult<Json<Value>> {
    ensure_engagement_tables(&state.db).await?;
    let nome = p.nome.trim();
    if nome.is_empty() {
        return Err(AppError::BadRequest("Informe o nome do brinde.".into()));
    }
    let descricao = p.descricao.as_deref().unwrap_or("").trim();
    let valor_min = p.valor_minimo_cents.unwrap_or(0).max(0);
    let ativo: i8 = if p.ativo.unwrap_or(true) { 1 } else { 0 };

    sqlx::query(
        "UPDATE deliv_brindes SET nome = ?, descricao = ?, valor_minimo_cents = ?, ativo = ? WHERE id = ? AND cliente_id = ?",
    )
    .bind(nome)
    .bind(descricao)
    .bind(valor_min)
    .bind(ativo)
    .bind(id)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({ "ok": true })))
}

async fn delete_gift(
    State(state): State<AppState>,
    claims: Claims,
    Path(id): Path<i32>,
) -> ApiResult<Json<Value>> {
    ensure_engagement_tables(&state.db).await?;
    sqlx::query("DELETE FROM deliv_brindes WHERE id = ? AND cliente_id = ?")
        .bind(id)
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(FromRow)]
struct ReviewRow {
    id: i32,
    pedido_sequencial: i32,
    customer_name: String,
    rating: i8,
    tags_json: Option<String>,
    comment: Option<String>,
    created_at: String,
}

#[derive(Serialize)]
struct ReviewDto {
    id: i32,
    pedido_sequencial: i32,
    customer_name: String,
    rating: i8,
    tags: Vec<String>,
    comment: String,
    created_at: String,
}

async fn list_reviews(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    ensure_engagement_tables(&state.db).await?;
    let rows: Vec<ReviewRow> = sqlx::query_as(
        r#"
        SELECT id, pedido_sequencial, customer_name, CAST(rating AS SIGNED) AS rating,
               tags_json, comment,
               DATE_FORMAT(created_at, '%d/%m/%Y %H:%i') AS created_at
        FROM deliv_avaliacoes
        WHERE cliente_id = ?
        ORDER BY id DESC
        LIMIT 100
        "#,
    )
    .bind(claims.cliente_id)
    .fetch_all(&state.db)
    .await?;

    let mut counts = [0i64; 6];
    let mut sum: i64 = 0;
    let total = rows.len() as i64;
    let reviews: Vec<ReviewDto> = rows
        .into_iter()
        .map(|r| {
            let star = r.rating.clamp(1, 5) as usize;
            counts[star] += 1;
            sum += star as i64;
            let tags: Vec<String> = r
                .tags_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            ReviewDto {
                id: r.id,
                pedido_sequencial: r.pedido_sequencial,
                customer_name: r.customer_name,
                rating: r.rating,
                tags,
                comment: r.comment.unwrap_or_default(),
                created_at: r.created_at,
            }
        })
        .collect();

    let average = if total > 0 {
        ((sum as f64 / total as f64) * 10.0).round() / 10.0
    } else {
        0.0
    };

    Ok(Json(json!({
        "average": average,
        "total": total,
        "distribution": {
            "5": counts[5],
            "4": counts[4],
            "3": counts[3],
            "2": counts[2],
            "1": counts[1],
        },
        "reviews": reviews,
    })))
}

async fn get_order_review(
    State(state): State<AppState>,
    Path(rastreio): Path<String>,
) -> ApiResult<Json<Value>> {
    ensure_engagement_tables(&state.db).await?;
    let row: Option<ReviewRow> = sqlx::query_as(
        r#"
        SELECT id, pedido_sequencial, customer_name, CAST(rating AS SIGNED) AS rating,
               tags_json, comment,
               DATE_FORMAT(created_at, '%d/%m/%Y %H:%i') AS created_at
        FROM deliv_avaliacoes
        WHERE rastreio = ?
        LIMIT 1
        "#,
    )
    .bind(rastreio.trim())
    .fetch_optional(&state.db)
    .await?;

    if let Some(r) = row {
        let tags: Vec<String> = r
            .tags_json
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        Ok(Json(json!({
            "reviewed": true,
            "review": ReviewDto {
                id: r.id,
                pedido_sequencial: r.pedido_sequencial,
                customer_name: r.customer_name,
                rating: r.rating,
                tags,
                comment: r.comment.unwrap_or_default(),
                created_at: r.created_at,
            }
        })))
    } else {
        Ok(Json(json!({ "reviewed": false, "review": null })))
    }
}

#[derive(Deserialize)]
struct SubmitReviewPayload {
    rating: i8,
    tags: Option<Vec<String>>,
    comment: Option<String>,
}

async fn submit_order_review(
    State(state): State<AppState>,
    Path(rastreio): Path<String>,
    Json(p): Json<SubmitReviewPayload>,
) -> ApiResult<Json<Value>> {
    ensure_engagement_tables(&state.db).await?;
    let rating = p.rating.clamp(1, 5);

    let order: Option<(i32, i32, i32, i32, String)> = sqlx::query_as(
        r#"
        SELECT dp.pedido_num, dp.cliente_id, dp.pedido_sequencial,
               CAST(dp.status AS SIGNED) AS status,
               COALESCE(du.nome, 'Cliente')
        FROM deliv_pedidos dp
        LEFT JOIN deliv_user du ON du.id = dp.user_id
        WHERE dp.rastreio = ?
        LIMIT 1
        "#,
    )
    .bind(rastreio.trim())
    .fetch_optional(&state.db)
    .await?;

    let Some((pedido_num, cliente_id, pedido_sequencial, status, customer_name)) = order else {
        return Err(AppError::NotFound("Pedido não encontrado.".into()));
    };

    if status != 4 && status != 6 {
        return Err(AppError::BadRequest(
            "Você só pode avaliar o pedido após a entrega/conclusão.".into(),
        ));
    }

    let tags_vec: Vec<String> = p
        .tags
        .unwrap_or_default()
        .into_iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .take(8)
        .collect();
    let tags_json = serde_json::to_string(&tags_vec).unwrap_or_else(|_| "[]".to_string());
    let comment = p.comment.as_deref().unwrap_or("").trim().to_string();

    sqlx::query(
        r#"
        INSERT INTO deliv_avaliacoes
            (cliente_id, pedido_num, pedido_sequencial, rastreio, customer_name, rating, tags_json, comment)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            rating = VALUES(rating),
            tags_json = VALUES(tags_json),
            comment = VALUES(comment)
        "#,
    )
    .bind(cliente_id)
    .bind(pedido_num)
    .bind(pedido_sequencial)
    .bind(rastreio.trim())
    .bind(&customer_name)
    .bind(rating)
    .bind(&tags_json)
    .bind(&comment)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "rating": rating,
        "message": "Avaliação enviada com sucesso! Obrigado pelo feedback."
    })))
}
