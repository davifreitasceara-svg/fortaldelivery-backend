use axum::{
    extract::State,
    routing::{get, post},
    Json, Router,
};
use chrono::{Duration, NaiveDateTime, Utc};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{FromRow, MySqlPool};

use crate::{
    auth::Claims,
    error::{ApiResult, AppError},
    state::AppState,
};

const IFOOD_BASE_URL: &str = "https://merchant-api.ifood.com.br";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ifood/config", get(get_config).put(save_config))
        .route("/ifood/user-code", post(request_user_code))
        .route("/ifood/authorize", post(exchange_authorization_code))
        .route("/ifood/test", post(test_connection))
        .route("/ifood/poll", post(manual_poll))
}

pub async fn ensure_ifood_tables(db: &MySqlPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_ifood_config (
            cliente_id INT PRIMARY KEY,
            mode VARCHAR(20) NOT NULL DEFAULT 'centralized',
            client_id VARCHAR(255) NOT NULL DEFAULT '',
            client_secret VARCHAR(255) NOT NULL DEFAULT '',
            merchant_id VARCHAR(120) NOT NULL DEFAULT '',
            access_token TEXT NULL,
            refresh_token TEXT NULL,
            token_expires_at DATETIME NULL,
            user_code VARCHAR(64) NULL,
            authorization_code_verifier VARCHAR(255) NULL,
            verification_url VARCHAR(500) NULL,
            auto_accept TINYINT(1) NOT NULL DEFAULT 0,
            enabled TINYINT(1) NOT NULL DEFAULT 0,
            last_poll_at DATETIME NULL,
            last_error TEXT NULL,
            updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_ifood_orders (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            ifood_order_id VARCHAR(120) NOT NULL,
            display_id VARCHAR(64) NOT NULL DEFAULT '',
            pedido_num INT NOT NULL,
            order_type VARCHAR(40) NOT NULL DEFAULT 'DELIVERY',
            ifood_status VARCHAR(40) NOT NULL DEFAULT 'PLACED',
            raw_json LONGTEXT NULL,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE KEY uq_ifood_order (cliente_id, ifood_order_id),
            KEY idx_ifood_pedido_num (cliente_id, pedido_num)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    Ok(())
}

#[derive(FromRow, Clone)]
struct IfoodConfigRow {
    cliente_id: i32,
    mode: String,
    client_id: String,
    client_secret: String,
    merchant_id: String,
    access_token: Option<String>,
    refresh_token: Option<String>,
    token_expires_at: Option<NaiveDateTime>,
    user_code: Option<String>,
    authorization_code_verifier: Option<String>,
    verification_url: Option<String>,
    auto_accept: i8,
    enabled: i8,
    last_poll_at: Option<NaiveDateTime>,
    last_error: Option<String>,
}

#[derive(Serialize)]
struct IfoodConfigResponse {
    mode: String,
    client_id: String,
    has_secret: bool,
    merchant_id: String,
    auto_accept: bool,
    enabled: bool,
    connected: bool,
    user_code: Option<String>,
    verification_url: Option<String>,
    last_poll_at: Option<String>,
    last_error: Option<String>,
    imported_count: i64,
}

#[derive(Deserialize)]
struct SaveIfoodConfigPayload {
    mode: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    merchant_id: Option<String>,
    auto_accept: Option<bool>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
struct AuthorizePayload {
    authorization_code: String,
}

fn build_http() -> Client {
    Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap_or_else(|_| Client::new())
}

async fn load_config_row(db: &MySqlPool, cliente_id: i32) -> ApiResult<Option<IfoodConfigRow>> {
    ensure_ifood_tables(db).await?;
    let row = sqlx::query_as::<_, IfoodConfigRow>(
        r#"
        SELECT cliente_id, mode, client_id, client_secret, merchant_id,
               access_token, refresh_token, token_expires_at,
               user_code, authorization_code_verifier, verification_url,
               CAST(auto_accept AS SIGNED) AS auto_accept,
               CAST(enabled AS SIGNED) AS enabled,
               last_poll_at, last_error
        FROM deliv_ifood_config
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

async fn get_config(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<IfoodConfigResponse>> {
    let row = load_config_row(&state.db, claims.cliente_id).await?;
    let imported_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM deliv_ifood_orders WHERE cliente_id = ?",
    )
    .bind(claims.cliente_id)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    if let Some(r) = row {
        let has_token = r
            .access_token
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let connected = r.enabled == 1 && has_token && !r.client_id.trim().is_empty();
        Ok(Json(IfoodConfigResponse {
            mode: r.mode,
            client_id: r.client_id,
            has_secret: !r.client_secret.trim().is_empty(),
            merchant_id: r.merchant_id,
            auto_accept: r.auto_accept == 1,
            enabled: r.enabled == 1,
            connected,
            user_code: r.user_code,
            verification_url: r.verification_url,
            last_poll_at: r
                .last_poll_at
                .map(|dt| dt.format("%Y-%m-%d %H:%M:%S").to_string()),
            last_error: r.last_error,
            imported_count,
        }))
    } else {
        // Fallback: lê merchant_id legado de deliv_cliente se existir
        let legacy_mid: Option<String> = sqlx::query_scalar(
            "SELECT ifood_merchant_id FROM deliv_cliente WHERE id = ? LIMIT 1",
        )
        .bind(claims.cliente_id)
        .fetch_optional(&state.db)
        .await?
        .flatten();

        Ok(Json(IfoodConfigResponse {
            mode: "centralized".to_string(),
            client_id: String::new(),
            has_secret: false,
            merchant_id: legacy_mid.unwrap_or_default(),
            auto_accept: false,
            enabled: false,
            connected: false,
            user_code: None,
            verification_url: None,
            last_poll_at: None,
            last_error: None,
            imported_count,
        }))
    }
}

async fn save_config(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SaveIfoodConfigPayload>,
) -> ApiResult<Json<Value>> {
    ensure_ifood_tables(&state.db).await?;
    let existing = load_config_row(&state.db, claims.cliente_id).await?;

    let mode = match p.mode.as_deref() {
        Some("distributed") => "distributed".to_string(),
        Some("centralized") => "centralized".to_string(),
        _ => existing
            .as_ref()
            .map(|r| r.mode.clone())
            .unwrap_or_else(|| "centralized".to_string()),
    };

    let client_id = p
        .client_id
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| existing.as_ref().map(|r| r.client_id.clone()).unwrap_or_default());

    let incoming_secret = p.client_secret.map(|s| s.trim().to_string()).unwrap_or_default();
    let client_secret = if !incoming_secret.is_empty() {
        incoming_secret
    } else {
        existing
            .as_ref()
            .map(|r| r.client_secret.clone())
            .unwrap_or_default()
    };

    let merchant_id = p
        .merchant_id
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| existing.as_ref().map(|r| r.merchant_id.clone()).unwrap_or_default());

    let auto_accept = p
        .auto_accept
        .map(|b| if b { 1i8 } else { 0i8 })
        .unwrap_or_else(|| existing.as_ref().map(|r| r.auto_accept).unwrap_or(0));

    let enabled = p
        .enabled
        .map(|b| if b { 1i8 } else { 0i8 })
        .unwrap_or_else(|| existing.as_ref().map(|r| r.enabled).unwrap_or(0));

    // Se mudou credenciais ou modo, limpa token em cache para forçar nova autenticação
    let creds_changed = existing
        .as_ref()
        .map(|e| e.client_id != client_id || e.client_secret != client_secret || e.mode != mode)
        .unwrap_or(true);

    if existing.is_some() {
        if creds_changed {
            sqlx::query(
                r#"
                UPDATE deliv_ifood_config
                SET mode = ?, client_id = ?, client_secret = ?, merchant_id = ?,
                    auto_accept = ?, enabled = ?,
                    access_token = NULL, token_expires_at = NULL, last_error = NULL
                WHERE cliente_id = ?
                "#,
            )
            .bind(&mode)
            .bind(&client_id)
            .bind(&client_secret)
            .bind(&merchant_id)
            .bind(auto_accept)
            .bind(enabled)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
        } else {
            sqlx::query(
                r#"
                UPDATE deliv_ifood_config
                SET merchant_id = ?, auto_accept = ?, enabled = ?
                WHERE cliente_id = ?
                "#,
            )
            .bind(&merchant_id)
            .bind(auto_accept)
            .bind(enabled)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await?;
        }
    } else {
        sqlx::query(
            r#"
            INSERT INTO deliv_ifood_config
                (cliente_id, mode, client_id, client_secret, merchant_id, auto_accept, enabled)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(claims.cliente_id)
        .bind(&mode)
        .bind(&client_id)
        .bind(&client_secret)
        .bind(&merchant_id)
        .bind(auto_accept)
        .bind(enabled)
        .execute(&state.db)
        .await?;
    }

    // Sincroniza também os campos legados em deliv_cliente
    let _ = sqlx::query(
        "UPDATE deliv_cliente SET ifood_merchant_id = ?, ifood_connected = ? WHERE id = ?",
    )
    .bind(&merchant_id)
    .bind(if enabled == 1 { 1 } else { 0 })
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await;

    Ok(Json(json!({ "ok": true })))
}

async fn get_valid_access_token(
    db: &MySqlPool,
    http: &Client,
    cliente_id: i32,
) -> Result<(String, IfoodConfigRow), String> {
    let cfg = load_config_row(db, cliente_id)
        .await
        .map_err(|e| format!("Erro ao ler config iFood: {e:?}"))?
        .ok_or_else(|| "Integração iFood não configurada nesta loja.".to_string())?;

    if cfg.client_id.trim().is_empty() || cfg.client_secret.trim().is_empty() {
        return Err("Informe o Client ID e o Client Secret do seu aplicativo iFood.".to_string());
    }

    let now = Utc::now().naive_utc();
    if let (Some(tok), Some(exp)) = (&cfg.access_token, cfg.token_expires_at) {
        if !tok.trim().is_empty() && exp > now + Duration::minutes(2) {
            return Ok((tok.clone(), cfg));
        }
    }

    let url = format!("{IFOOD_BASE_URL}/authentication/v1.0/oauth/token");
    let mut form_params: Vec<(&str, String)> = vec![
        ("clientId", cfg.client_id.clone()),
        ("clientSecret", cfg.client_secret.clone()),
    ];

    if cfg.mode == "distributed" {
        let rt = cfg
            .refresh_token
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                "Aplicativo Distribuído ainda não autorizado. Gere o código e autorize no Portal do Parceiro iFood."
                    .to_string()
            })?;
        form_params.push(("grantType", "refresh_token".to_string()));
        form_params.push(("refreshToken", rt));
    } else {
        form_params.push(("grantType", "client_credentials".to_string()));
    }

    let resp = http
        .post(&url)
        .form(&form_params)
        .send()
        .await
        .map_err(|e| format!("Falha de rede ao autenticar no iFood: {e}"))?;

    let status = resp.status();
    let body_text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = format!("Erro iFood OAuth ({}): {}", status.as_u16(), body_text);
        let _ = sqlx::query("UPDATE deliv_ifood_config SET last_error = ? WHERE cliente_id = ?")
            .bind(&msg)
            .bind(cliente_id)
            .execute(db)
            .await;
        return Err(msg);
    }

    let json_val: Value = serde_json::from_str(&body_text)
        .map_err(|e| format!("Resposta inválida do iFood OAuth: {e}"))?;
    let access_token = json_val
        .get("accessToken")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "iFood não retornou accessToken".to_string())?
        .to_string();
    let expires_in = json_val
        .get("expiresIn")
        .and_then(|v| v.as_i64())
        .unwrap_or(10800);
    let new_refresh = json_val
        .get("refreshToken")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| cfg.refresh_token.clone());

    let expires_at = Utc::now().naive_utc() + Duration::seconds(expires_in.max(60));
    let _ = sqlx::query(
        r#"
        UPDATE deliv_ifood_config
        SET access_token = ?, refresh_token = ?, token_expires_at = ?, last_error = NULL
        WHERE cliente_id = ?
        "#,
    )
    .bind(&access_token)
    .bind(&new_refresh)
    .bind(expires_at)
    .bind(cliente_id)
    .execute(db)
    .await;

    let mut updated = cfg;
    updated.access_token = Some(access_token.clone());
    updated.refresh_token = new_refresh;
    updated.token_expires_at = Some(expires_at);
    Ok((access_token, updated))
}

async fn request_user_code(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    let cfg = load_config_row(&state.db, claims.cliente_id)
        .await?
        .ok_or_else(|| AppError::BadRequest("Salve o Client ID primeiro.".into()))?;

    if cfg.client_id.trim().is_empty() {
        return Err(AppError::BadRequest("Client ID não configurado.".into()));
    }

    let http = build_http();
    let url = format!("{IFOOD_BASE_URL}/authentication/v1.0/oauth/userCode");
    let resp = http
        .post(&url)
        .form(&[("clientId", cfg.client_id.as_str())])
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Falha ao pedir userCode no iFood: {e}")))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(AppError::BadRequest(format!(
            "iFood recusou userCode ({}): {}",
            status.as_u16(),
            text
        )));
    }

    let v: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Internal(format!("JSON inválido do iFood: {e}")))?;
    let user_code = v
        .get("userCode")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    let verifier = v
        .get("authorizationCodeVerifier")
        .and_then(|x| x.as_str())
        .unwrap_or_default()
        .to_string();
    let verification_url = v
        .get("verificationUrlComplete")
        .or_else(|| v.get("verificationUrl"))
        .and_then(|x| x.as_str())
        .unwrap_or("https://portal.ifood.com.br/apps/code")
        .to_string();

    sqlx::query(
        r#"
        UPDATE deliv_ifood_config
        SET user_code = ?, authorization_code_verifier = ?, verification_url = ?, last_error = NULL
        WHERE cliente_id = ?
        "#,
    )
    .bind(&user_code)
    .bind(&verifier)
    .bind(&verification_url)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({
        "ok": true,
        "user_code": user_code,
        "verification_url": verification_url,
    })))
}

async fn exchange_authorization_code(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<AuthorizePayload>,
) -> ApiResult<Json<Value>> {
    let auth_code = p.authorization_code.trim();
    if auth_code.is_empty() {
        return Err(AppError::BadRequest("Informe o código de autorização.".into()));
    }

    let cfg = load_config_row(&state.db, claims.cliente_id)
        .await?
        .ok_or_else(|| AppError::BadRequest("Configuração iFood não encontrada.".into()))?;

    let verifier = cfg
        .authorization_code_verifier
        .clone()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            AppError::BadRequest("Gere o código de vínculo (Passo 1) antes de autorizar.".into())
        })?;

    let http = build_http();
    let url = format!("{IFOOD_BASE_URL}/authentication/v1.0/oauth/token");
    let resp = http
        .post(&url)
        .form(&[
            ("grantType", "authorization_code"),
            ("clientId", cfg.client_id.as_str()),
            ("clientSecret", cfg.client_secret.as_str()),
            ("authorizationCode", auth_code),
            ("authorizationCodeVerifier", verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Falha ao trocar código no iFood: {e}")))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(AppError::BadRequest(format!(
            "Código recusado pelo iFood ({}): {}",
            status.as_u16(),
            text
        )));
    }

    let v: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Internal(format!("JSON inválido do iFood: {e}")))?;
    let access_token = v
        .get("accessToken")
        .and_then(|x| x.as_str())
        .ok_or_else(|| AppError::Internal("iFood não retornou accessToken".into()))?;
    let refresh_token = v
        .get("refreshToken")
        .and_then(|x| x.as_str())
        .unwrap_or_default();
    let expires_in = v.get("expiresIn").and_then(|x| x.as_i64()).unwrap_or(10800);
    let expires_at = Utc::now().naive_utc() + Duration::seconds(expires_in.max(60));

    sqlx::query(
        r#"
        UPDATE deliv_ifood_config
        SET access_token = ?, refresh_token = ?, token_expires_at = ?,
            enabled = 1, last_error = NULL
        WHERE cliente_id = ?
        "#,
    )
    .bind(access_token)
    .bind(refresh_token)
    .bind(expires_at)
    .bind(claims.cliente_id)
    .execute(&state.db)
    .await?;

    let _ = sqlx::query("UPDATE deliv_cliente SET ifood_connected = 1 WHERE id = ?")
        .bind(claims.cliente_id)
        .execute(&state.db)
        .await;

    Ok(Json(json!({ "ok": true, "message": "Loja autorizada no iFood com sucesso!" })))
}

async fn test_connection(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    let http = build_http();
    let (token, cfg) = get_valid_access_token(&state.db, &http, claims.cliente_id)
        .await
        .map_err(AppError::BadRequest)?;

    let url = format!("{IFOOD_BASE_URL}/merchant/v1.0/merchants");
    let resp = http
        .get(&url)
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| AppError::Internal(format!("Erro ao listar lojas no iFood: {e}")))?;

    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(AppError::BadRequest(format!(
            "Token gerado, mas iFood retornou erro ao listar lojas ({}): {}",
            status.as_u16(),
            text
        )));
    }

    let merchants: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!([]));
    let mut auto_merchant_id = cfg.merchant_id.clone();

    // Se a loja ainda não tinha Merchant ID salvo e o iFood retornou lojas, preenche automaticamente a primeira
    if auto_merchant_id.trim().is_empty() {
        if let Some(first_id) = merchants
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|m| m.get("id"))
            .and_then(|id| id.as_str())
        {
            auto_merchant_id = first_id.to_string();
            let _ = sqlx::query(
                "UPDATE deliv_ifood_config SET merchant_id = ?, enabled = 1 WHERE cliente_id = ?",
            )
            .bind(&auto_merchant_id)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await;
            let _ = sqlx::query(
                "UPDATE deliv_cliente SET ifood_merchant_id = ?, ifood_connected = 1 WHERE id = ?",
            )
            .bind(&auto_merchant_id)
            .bind(claims.cliente_id)
            .execute(&state.db)
            .await;
        }
    }

    Ok(Json(json!({
        "ok": true,
        "merchant_id": auto_merchant_id,
        "merchants": merchants,
    })))
}

async fn manual_poll(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    let http = build_http();
    match poll_merchant_events(&state.db, &http, claims.cliente_id).await {
        Ok(summary) => Ok(Json(summary)),
        Err(msg) => Err(AppError::BadRequest(msg)),
    }
}

pub async fn poll_merchant_events(
    db: &MySqlPool,
    http: &Client,
    cliente_id: i32,
) -> Result<Value, String> {
    let (token, cfg) = get_valid_access_token(db, http, cliente_id).await?;
    let url = format!("{IFOOD_BASE_URL}/order/v1.0/events:polling");

    let mut req = http.get(&url).bearer_auth(&token);
    if !cfg.merchant_id.trim().is_empty() {
        req = req.header("x-polling-merchants", cfg.merchant_id.trim());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Erro de rede no polling iFood: {e}"))?;

    let status = resp.status();
    let now_naive = Utc::now().naive_utc();

    if status.as_u16() == 204 {
        let _ = sqlx::query(
            "UPDATE deliv_ifood_config SET last_poll_at = ?, last_error = NULL WHERE cliente_id = ?",
        )
        .bind(now_naive)
        .bind(cliente_id)
        .execute(db)
        .await;
        return Ok(json!({
            "ok": true,
            "events_received": 0,
            "orders_imported": 0,
            "orders_updated": 0,
        }));
    }

    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let msg = format!("Erro no polling iFood ({}): {}", status.as_u16(), body);
        let _ = sqlx::query(
            "UPDATE deliv_ifood_config SET last_poll_at = ?, last_error = ? WHERE cliente_id = ?",
        )
        .bind(now_naive)
        .bind(&msg)
        .bind(cliente_id)
        .execute(db)
        .await;
        return Err(msg);
    }

    let events: Vec<Value> = serde_json::from_str(&body).unwrap_or_default();
    let mut ack_ids: Vec<Value> = Vec::new();
    let mut imported = 0i32;
    let mut updated = 0i32;

    for ev in &events {
        let ev_id = ev.get("id").and_then(|v| v.as_str()).unwrap_or_default();
        let order_id = ev.get("orderId").and_then(|v| v.as_str()).unwrap_or_default();
        let code = ev
            .get("code")
            .or_else(|| ev.get("fullCode"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_uppercase();

        if !ev_id.is_empty() {
            ack_ids.push(json!({ "id": ev_id }));
        }
        if order_id.is_empty() {
            continue;
        }

        match code.as_str() {
            "PLC" | "PLACED" => {
                match import_ifood_order(db, http, &token, &cfg, order_id).await {
                    Ok(true) => imported += 1,
                    Ok(false) => {}
                    Err(e) => {
                        tracing::warn!("Falha ao importar pedido iFood {order_id}: {e}");
                    }
                }
            }
            "CFM" | "CONFIRMED" => {
                if update_local_ifood_status(db, cliente_id, order_id, 2, "CONFIRMED").await {
                    updated += 1;
                }
            }
            "PRS" | "PREPARATION_STARTED" => {
                if update_local_ifood_status(db, cliente_id, order_id, 2, "PREPARATION_STARTED")
                    .await
                {
                    updated += 1;
                }
            }
            "RTP" | "READY_TO_PICKUP" => {
                if update_local_ifood_status(db, cliente_id, order_id, 12, "READY_TO_PICKUP").await
                {
                    updated += 1;
                }
            }
            "DSP" | "DISPATCHED" => {
                if update_local_ifood_status(db, cliente_id, order_id, 3, "DISPATCHED").await {
                    updated += 1;
                }
            }
            "CON" | "CONCLUDED" => {
                if update_local_ifood_status(db, cliente_id, order_id, 4, "CONCLUDED").await {
                    updated += 1;
                }
            }
            "CAN" | "CANCELLED" => {
                if update_local_ifood_status(db, cliente_id, order_id, 5, "CANCELLED").await {
                    updated += 1;
                }
            }
            _ => {}
        }
    }

    // Acknowledgment obrigatório para o iFood não reenviar os mesmos eventos
    if !ack_ids.is_empty() {
        let ack_url = format!("{IFOOD_BASE_URL}/order/v1.0/events/acknowledgment");
        let _ = http
            .post(&ack_url)
            .bearer_auth(&token)
            .json(&ack_ids)
            .send()
            .await;
    }

    let _ = sqlx::query(
        "UPDATE deliv_ifood_config SET last_poll_at = ?, last_error = NULL WHERE cliente_id = ?",
    )
    .bind(now_naive)
    .bind(cliente_id)
    .execute(db)
    .await;

    Ok(json!({
        "ok": true,
        "events_received": events.len(),
        "orders_imported": imported,
        "orders_updated": updated,
    }))
}

async fn update_local_ifood_status(
    db: &MySqlPool,
    cliente_id: i32,
    ifood_order_id: &str,
    local_status: i32,
    ifood_status: &str,
) -> bool {
    let pedido_num: Option<i32> = sqlx::query_scalar(
        "SELECT pedido_num FROM deliv_ifood_orders WHERE cliente_id = ? AND ifood_order_id = ? LIMIT 1",
    )
    .bind(cliente_id)
    .bind(ifood_order_id)
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    let Some(pnum) = pedido_num else {
        return false;
    };

    let _ = sqlx::query(
        "UPDATE deliv_ifood_orders SET ifood_status = ? WHERE cliente_id = ? AND ifood_order_id = ?",
    )
    .bind(ifood_status)
    .bind(cliente_id)
    .bind(ifood_order_id)
    .execute(db)
    .await;

    let _ = sqlx::query(
        "UPDATE deliv_pedidos SET status = ? WHERE pedido_num = ? AND cliente_id = ?",
    )
    .bind(local_status)
    .bind(pnum)
    .bind(cliente_id)
    .execute(db)
    .await;

    true
}

fn reais_to_cents(v: Option<&Value>) -> i32 {
    v.and_then(|x| x.as_f64())
        .map(|f| (f * 100.0).round() as i32)
        .unwrap_or(0)
}

async fn import_ifood_order(
    db: &MySqlPool,
    http: &Client,
    token: &str,
    cfg: &IfoodConfigRow,
    ifood_order_id: &str,
) -> Result<bool, String> {
    // Evita duplicação se já foi importado
    let already: Option<i32> = sqlx::query_scalar(
        "SELECT pedido_num FROM deliv_ifood_orders WHERE cliente_id = ? AND ifood_order_id = ? LIMIT 1",
    )
    .bind(cfg.cliente_id)
    .bind(ifood_order_id)
    .fetch_optional(db)
    .await
    .map_err(|e| format!("DB erro: {e}"))?;

    if already.is_some() {
        return Ok(false);
    }

    let detail_url = format!("{IFOOD_BASE_URL}/order/v1.0/orders/{ifood_order_id}");
    let resp = http
        .get(&detail_url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("Erro ao buscar detalhes do pedido iFood: {e}"))?;

    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let txt = resp.text().await.unwrap_or_default();
        return Err(format!("iFood order detail ({code}): {txt}"));
    }

    let raw_text = resp.text().await.unwrap_or_default();
    let order: Value = serde_json::from_str(&raw_text)
        .map_err(|e| format!("JSON inválido nos detalhes do pedido: {e}"))?;

    let display_id = order
        .get("displayId")
        .and_then(|v| v.as_str())
        .unwrap_or("IFOOD")
        .to_string();

    let order_type = order
        .get("orderType")
        .and_then(|v| v.as_str())
        .unwrap_or("DELIVERY")
        .to_uppercase();

    let customer_name = order
        .pointer("/customer/name")
        .and_then(|v| v.as_str())
        .unwrap_or("Cliente iFood")
        .to_string();

    let customer_phone = order
        .pointer("/customer/phone/number")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let customer_phone_code = order
        .pointer("/customer/phone/localizer")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let full_phone = if !customer_phone_code.is_empty() && !customer_phone.is_empty() {
        format!("{customer_phone} (ID {customer_phone_code})")
    } else {
        customer_phone.clone()
    };

    // Endereço de entrega
    let addr = order.pointer("/delivery/deliveryAddress");
    let street = addr
        .and_then(|a| a.get("streetName"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let number = addr
        .and_then(|a| a.get("streetNumber"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let neighborhood = addr
        .and_then(|a| a.get("neighborhood"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let complement = addr
        .and_then(|a| a.get("complement"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let reference = addr
        .and_then(|a| a.get("reference"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let city = addr
        .and_then(|a| a.get("city"))
        .and_then(|v| v.as_str())
        .unwrap_or("Fortaleza");
    let state_uf = addr
        .and_then(|a| a.get("state"))
        .and_then(|v| v.as_str())
        .unwrap_or("CE");
    let postal_code = addr
        .and_then(|a| a.get("postalCode"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let lat = addr
        .and_then(|a| a.pointer("/coordinates/latitude"))
        .and_then(|v| v.as_f64())
        .map(|f| f.to_string())
        .unwrap_or_default();
    let lng = addr
        .and_then(|a| a.pointer("/coordinates/longitude"))
        .and_then(|v| v.as_f64())
        .map(|f| f.to_string())
        .unwrap_or_default();

    // Cria ou reutiliza cliente em deliv_user
    let user_id: i32 = if !customer_phone.trim().is_empty() {
        let existing_uid: Option<i32> = sqlx::query_scalar(
            "SELECT id FROM deliv_user WHERE cliente_id = ? AND celular = ? LIMIT 1",
        )
        .bind(cfg.cliente_id)
        .bind(&full_phone)
        .fetch_optional(db)
        .await
        .ok()
        .flatten();

        if let Some(uid) = existing_uid {
            uid
        } else {
            let res = sqlx::query(
                r#"
                INSERT INTO deliv_user
                    (cliente_id, nome, celular, bairro, endereco, rua, numero, complemento, cep, cidade, estado, lat, lng, data_ultima_compra)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NOW())
                "#,
            )
            .bind(cfg.cliente_id)
            .bind(&customer_name)
            .bind(&full_phone)
            .bind(neighborhood)
            .bind(street)
            .bind(street)
            .bind(number)
            .bind(complement)
            .bind(postal_code)
            .bind(city)
            .bind(state_uf)
            .bind(&lat)
            .bind(&lng)
            .execute(db)
            .await
            .map_err(|e| format!("Erro ao criar cliente iFood: {e}"))?;
            res.last_insert_id() as i32
        }
    } else {
        let res = sqlx::query(
            r#"
            INSERT INTO deliv_user
                (cliente_id, nome, celular, bairro, endereco, rua, numero, complemento, cep, cidade, estado, lat, lng, data_ultima_compra)
            VALUES (?, ?, '', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NOW())
            "#,
        )
        .bind(cfg.cliente_id)
        .bind(&customer_name)
        .bind(neighborhood)
        .bind(street)
        .bind(street)
        .bind(number)
        .bind(complement)
        .bind(postal_code)
        .bind(city)
        .bind(state_uf)
        .bind(&lat)
        .bind(&lng)
        .execute(db)
        .await
        .map_err(|e| format!("Erro ao criar cliente iFood: {e}"))?;
        res.last_insert_id() as i32
    };

    // Mapeia itens do iFood para o formato padrão do FortalDelivery
    let mut mapped_items: Vec<Value> = Vec::new();
    if let Some(items) = order.get("items").and_then(|v| v.as_array()) {
        for it in items {
            let name = it.get("name").and_then(|v| v.as_str()).unwrap_or("Item iFood");
            let qty = it.get("quantity").and_then(|v| v.as_i64()).unwrap_or(1) as i32;
            let unit_cents = reais_to_cents(it.get("unitPrice").or_else(|| it.get("price")));
            let obs = it
                .get("observations")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();

            let mut adicionais: Vec<Value> = Vec::new();
            if let Some(opts) = it.get("options").and_then(|v| v.as_array()) {
                for op in opts {
                    let op_name = op.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let op_qty = op.get("quantity").and_then(|v| v.as_i64()).unwrap_or(1) as i32;
                    let op_price = reais_to_cents(op.get("unitPrice").or_else(|| op.get("price")));
                    if !op_name.is_empty() {
                        adicionais.push(json!({
                            "adc_descr": op_name,
                            "adc_qtd": op_qty,
                            "adc_valor": op_price,
                        }));
                    }
                }
            }

            mapped_items.push(json!({
                "prd_id": 0,
                "prd_descr": name,
                "prd_qtd": qty,
                "prd_valor": unit_cents,
                "prd_obs": obs,
                "adicionais": adicionais,
            }));
        }
    }

    // Totais e pagamento
    let total_cents = reais_to_cents(order.pointer("/total/orderAmount"));
    let frete_cents = reais_to_cents(order.pointer("/total/deliveryFee"));
    let desconto_cents = reais_to_cents(order.pointer("/total/benefits"));

    let mut meio_pagamento = "iFood Online".to_string();
    let mut troco = String::new();
    if let Some(methods) = order.pointer("/payments/methods").and_then(|v| v.as_array()) {
        if let Some(m) = methods.first() {
            let method = m.get("method").and_then(|v| v.as_str()).unwrap_or("ONLINE");
            let prepaid = m.get("prepaid").and_then(|v| v.as_bool()).unwrap_or(true);
            meio_pagamento = if prepaid {
                format!("iFood Pago ({method})")
            } else {
                format!("iFood na Entrega ({method})")
            };
            if let Some(change_for) = m.pointer("/cash/changeFor").and_then(|v| v.as_f64()) {
                if change_for > 0.0 {
                    troco = format!("R$ {:.2}", change_for).replace('.', ",");
                }
            }
        }
    }

    let tipo_entrega = if order_type == "TAKEOUT" {
        "retirada"
    } else {
        "entrega"
    };

    let order_timing = order
        .get("orderTiming")
        .and_then(|v| v.as_str())
        .unwrap_or("IMMEDIATE");
    let is_scheduled = order_timing == "SCHEDULED";
    let schedule_str = order
        .pointer("/schedule/deliveryDateTimeStart")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let pickup_code = order
        .pointer("/delivery/pickupCode")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let dados_entrega = json!({
        "origem": "ifood",
        "ifood_order_id": ifood_order_id,
        "ifood_display_id": display_id,
        "ifood_pickup_code": pickup_code,
        "rua": street,
        "endereco": street,
        "numero": number,
        "bairro": neighborhood,
        "complemento": complement,
        "referencia": reference,
        "cidade": city,
        "estado": state_uf,
        "cep": postal_code,
        "agendado": is_scheduled,
        "data_agendamento": schedule_str,
    });

    // Próximo sequencial do dia
    let next_seq: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(pedido_sequencial), 0) + 1 FROM deliv_pedidos WHERE cliente_id = ? AND DATE(data_pedido) = CURDATE()",
    )
    .bind(cfg.cliente_id)
    .fetch_one(db)
    .await
    .unwrap_or(1);

    let mut initial_status = 1i32;
    let mut initial_ifood_status = "PLACED";

    // Se aceite automático estiver ligado, já confirma no iFood!
    if cfg.auto_accept == 1 {
        let confirm_url = format!("{IFOOD_BASE_URL}/order/v1.0/orders/{ifood_order_id}/confirm");
        if let Ok(r) = http.post(&confirm_url).bearer_auth(token).send().await {
            if r.status().is_success() {
                initial_status = 2;
                initial_ifood_status = "CONFIRMED";
            }
        }
    }

    let rastreio = format!("IFOOD-{display_id}");
    let pedido_json = serde_json::to_string(&mapped_items).unwrap_or_else(|_| "[]".to_string());
    let dados_json = serde_json::to_string(&dados_entrega).unwrap_or_else(|_| "{}".to_string());

    let insert_res = sqlx::query(
        r#"
        INSERT INTO deliv_pedidos
            (pedido_sequencial, cliente_id, user_id, total, desconto, frete, cupom,
             meio_pagamento, tipo_entrega, dados_entrega, troco, pedido, status,
             data_pedido, rastreio, impresso, agendado, data_agendamento, nome_retirada)
        VALUES (?, ?, ?, ?, ?, ?, '', ?, ?, ?, ?, ?, ?, NOW(), ?, 0, ?, ?, ?)
        "#,
    )
    .bind(next_seq)
    .bind(cfg.cliente_id)
    .bind(user_id)
    .bind(total_cents)
    .bind(desconto_cents)
    .bind(frete_cents)
    .bind(&meio_pagamento)
    .bind(tipo_entrega)
    .bind(&dados_json)
    .bind(&troco)
    .bind(&pedido_json)
    .bind(initial_status)
    .bind(&rastreio)
    .bind(if is_scheduled { 1i8 } else { 0i8 })
    .bind(if is_scheduled { Some(schedule_str) } else { None })
    .bind(if tipo_entrega == "retirada" {
        Some(customer_name.as_str())
    } else {
        None
    })
    .execute(db)
    .await
    .map_err(|e| format!("Erro ao inserir pedido iFood no banco: {e}"))?;

    let pedido_num = insert_res.last_insert_id() as i32;

    let _ = sqlx::query(
        r#"
        INSERT IGNORE INTO deliv_ifood_orders
            (cliente_id, ifood_order_id, display_id, pedido_num, order_type, ifood_status, raw_json)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        "#,
    )
    .bind(cfg.cliente_id)
    .bind(ifood_order_id)
    .bind(&display_id)
    .bind(pedido_num)
    .bind(&order_type)
    .bind(initial_ifood_status)
    .bind(&raw_text)
    .execute(db)
    .await;

    tracing::info!(
        "Pedido iFood #{display_id} ({ifood_order_id}) importado como pedido_num={pedido_num} (cliente_id={})",
        cfg.cliente_id
    );

    Ok(true)
}

#[derive(FromRow)]
struct IfoodOrderLink {
    ifood_order_id: String,
    order_type: String,
    ifood_status: String,
}

/// Sincroniza automaticamente mudanças de status feitas no painel do FortalDelivery com a API do iFood.
pub async fn sync_order_status_to_ifood(
    db: MySqlPool,
    cliente_id: i32,
    pedido_num: i32,
    new_status: i32,
    motivo: Option<String>,
) {
    let link = sqlx::query_as::<_, IfoodOrderLink>(
        "SELECT ifood_order_id, order_type, ifood_status FROM deliv_ifood_orders WHERE cliente_id = ? AND pedido_num = ? LIMIT 1",
    )
    .bind(cliente_id)
    .bind(pedido_num)
    .fetch_optional(&db)
    .await
    .ok()
    .flatten();

    let Some(link) = link else {
        return;
    };

    let http = build_http();
    let Ok((token, _)) = get_valid_access_token(&db, &http, cliente_id).await else {
        return;
    };

    let oid = &link.ifood_order_id;
    let mut new_ifood_status: Option<&str> = None;

    match new_status {
        2 => {
            // Confirmar (se ainda estiver PLACED) + Iniciar Preparo
            if link.ifood_status == "PLACED" {
                let _ = http
                    .post(format!("{IFOOD_BASE_URL}/order/v1.0/orders/{oid}/confirm"))
                    .bearer_auth(&token)
                    .send()
                    .await;
            }
            let _ = http
                .post(format!(
                    "{IFOOD_BASE_URL}/order/v1.0/orders/{oid}/startPreparation"
                ))
                .bearer_auth(&token)
                .send()
                .await;
            new_ifood_status = Some("PREPARATION_STARTED");
        }
        12 => {
            // Pronto para Retirada
            let _ = http
                .post(format!(
                    "{IFOOD_BASE_URL}/order/v1.0/orders/{oid}/readyToPickup"
                ))
                .bearer_auth(&token)
                .send()
                .await;
            new_ifood_status = Some("READY_TO_PICKUP");
        }
        3 => {
            // Despachado / Saiu para Entrega
            if link.order_type == "TAKEOUT" {
                let _ = http
                    .post(format!(
                        "{IFOOD_BASE_URL}/order/v1.0/orders/{oid}/readyToPickup"
                    ))
                    .bearer_auth(&token)
                    .send()
                    .await;
                new_ifood_status = Some("READY_TO_PICKUP");
            } else {
                let _ = http
                    .post(format!("{IFOOD_BASE_URL}/order/v1.0/orders/{oid}/dispatch"))
                    .bearer_auth(&token)
                    .send()
                    .await;
                new_ifood_status = Some("DISPATCHED");
            }
        }
        5 => {
            // Solicitar cancelamento no iFood
            let reason = motivo
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Cancelado pelo restaurante");
            let _ = http
                .post(format!(
                    "{IFOOD_BASE_URL}/order/v1.0/orders/{oid}/requestCancellation"
                ))
                .bearer_auth(&token)
                .json(&json!({
                    "reason": reason,
                    "cancellationCode": "501"
                }))
                .send()
                .await;
            new_ifood_status = Some("CANCELLED");
        }
        _ => {}
    }

    if let Some(st) = new_ifood_status {
        let _ = sqlx::query(
            "UPDATE deliv_ifood_orders SET ifood_status = ? WHERE cliente_id = ? AND ifood_order_id = ?",
        )
        .bind(st)
        .bind(cliente_id)
        .bind(oid)
        .execute(&db)
        .await;
    }
}

/// Loop de polling em segundo plano (a cada 30 segundos, conforme especificação oficial do iFood).
pub fn spawn_ifood_poller(db: MySqlPool) {
    tokio::spawn(async move {
        let http = build_http();
        // Aguarda 5s após boot para iniciar
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let _ = ensure_ifood_tables(&db).await;

        let mut interval = tokio::time::interval(std::time::Duration::from_secs(30));
        loop {
            interval.tick().await;
            let active_clients: Vec<i32> = sqlx::query_scalar(
                "SELECT cliente_id FROM deliv_ifood_config WHERE enabled = 1 AND client_id <> '' AND client_secret <> ''",
            )
            .fetch_all(&db)
            .await
            .unwrap_or_default();

            for cid in active_clients {
                if let Err(e) = poll_merchant_events(&db, &http, cid).await {
                    tracing::warn!("iFood polling cliente_id={cid} falhou: {e}");
                }
            }
        }
    });
}
