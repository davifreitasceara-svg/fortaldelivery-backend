use axum::{
    extract::{Path, State},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use reqwest::Client;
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
        .route("/payment-gateway/config", get(get_config).put(save_config))
        .route("/payment-gateway/test", post(test_gateway))
}

pub fn public_router() -> Router<AppState> {
    Router::new()
        .route("/payment/create/{rastreio}", post(create_online_payment))
        .route("/payment/status/{rastreio}", get(check_online_payment_status))
        .route("/payment/webhook/{provider}", post(handle_webhook))
}

pub async fn ensure_gateway_tables(db: &MySqlPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_payment_gateways (
            cliente_id INT PRIMARY KEY,
            policy VARCHAR(30) NOT NULL DEFAULT 'optional',
            active_provider VARCHAR(30) NOT NULL DEFAULT 'none',
            sandbox_mode TINYINT(1) NOT NULL DEFAULT 1,
            accept_online_pix TINYINT(1) NOT NULL DEFAULT 1,
            accept_online_card TINYINT(1) NOT NULL DEFAULT 1,
            mp_public_key VARCHAR(255) NOT NULL DEFAULT '',
            mp_access_token VARCHAR(255) NOT NULL DEFAULT '',
            ps_token VARCHAR(255) NOT NULL DEFAULT '',
            ps_public_key TEXT NULL,
            require_customer_password TINYINT(1) NOT NULL DEFAULT 0,
            updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    let _ = sqlx::query(
        "ALTER TABLE deliv_payment_gateways ADD COLUMN IF NOT EXISTS require_customer_password TINYINT(1) NOT NULL DEFAULT 0",
    )
    .execute(db)
    .await;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS deliv_online_payments (
            id INT AUTO_INCREMENT PRIMARY KEY,
            cliente_id INT NOT NULL,
            pedido_num INT NOT NULL,
            rastreio VARCHAR(64) NOT NULL DEFAULT '',
            provider VARCHAR(30) NOT NULL,
            method VARCHAR(20) NOT NULL,
            external_id VARCHAR(120) NOT NULL DEFAULT '',
            status VARCHAR(40) NOT NULL DEFAULT 'pending',
            amount_cents INT NOT NULL DEFAULT 0,
            qr_code TEXT NULL,
            qr_code_base64 LONGTEXT NULL,
            checkout_url TEXT NULL,
            paid_at DATETIME NULL,
            created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE KEY uq_online_pay_pedido (cliente_id, pedido_num),
            KEY idx_online_pay_rastreio (rastreio)
        ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4
        "#,
    )
    .execute(db)
    .await?;

    Ok(())
}

#[derive(FromRow, Clone)]
pub struct GatewayConfigRow {
    pub cliente_id: i32,
    pub policy: String,
    pub active_provider: String,
    pub sandbox_mode: i8,
    pub accept_online_pix: i8,
    pub accept_online_card: i8,
    pub mp_public_key: String,
    pub mp_access_token: String,
    pub ps_token: String,
    pub ps_public_key: Option<String>,
    pub require_customer_password: i8,
}

#[derive(Serialize)]
struct GatewayConfigResponse {
    policy: String,
    active_provider: String,
    sandbox_mode: bool,
    accept_online_pix: bool,
    accept_online_card: bool,
    mp_public_key: String,
    has_mp_token: bool,
    has_ps_token: bool,
    ps_public_key: String,
    require_customer_password: bool,
}

#[derive(Serialize, Clone)]
pub struct PublicGatewaySummary {
    pub policy: String,
    pub active_provider: String,
    pub sandbox_mode: bool,
    pub accept_online_pix: bool,
    pub accept_online_card: bool,
    pub require_customer_password: bool,
}

#[derive(Serialize, FromRow, Clone)]
pub struct OnlinePaymentDto {
    pub provider: String,
    pub method: String,
    pub external_id: String,
    pub status: String,
    pub amount_cents: i32,
    pub qr_code: Option<String>,
    pub qr_code_base64: Option<String>,
    pub checkout_url: Option<String>,
}

#[derive(Deserialize)]
struct SaveGatewayPayload {
    policy: Option<String>,
    active_provider: Option<String>,
    sandbox_mode: Option<bool>,
    accept_online_pix: Option<bool>,
    accept_online_card: Option<bool>,
    mp_public_key: Option<String>,
    mp_access_token: Option<String>,
    ps_token: Option<String>,
    ps_public_key: Option<String>,
    require_customer_password: Option<bool>,
}

fn build_http() -> Client {
    Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .unwrap_or_else(|_| Client::new())
}

pub async fn load_gateway_config(
    db: &MySqlPool,
    cliente_id: i32,
) -> Result<Option<GatewayConfigRow>, sqlx::Error> {
    ensure_gateway_tables(db).await?;
    sqlx::query_as::<_, GatewayConfigRow>(
        r#"
        SELECT cliente_id, policy, active_provider,
               CAST(sandbox_mode AS SIGNED) AS sandbox_mode,
               CAST(accept_online_pix AS SIGNED) AS accept_online_pix,
               CAST(accept_online_card AS SIGNED) AS accept_online_card,
               mp_public_key, mp_access_token, ps_token, ps_public_key,
               CAST(COALESCE(require_customer_password, 0) AS SIGNED) AS require_customer_password
        FROM deliv_payment_gateways
        WHERE cliente_id = ?
        LIMIT 1
        "#,
    )
    .bind(cliente_id)
    .fetch_optional(db)
    .await
}

pub async fn load_public_gateway_summary(
    db: &MySqlPool,
    cliente_id: i32,
) -> PublicGatewaySummary {
    if let Ok(Some(r)) = load_gateway_config(db, cliente_id).await {
        let has_creds = match r.active_provider.as_str() {
            "mercadopago" => !r.mp_access_token.trim().is_empty(),
            "pagseguro" => !r.ps_token.trim().is_empty(),
            _ => false,
        };
        PublicGatewaySummary {
            policy: r.policy,
            active_provider: if has_creds {
                r.active_provider
            } else {
                "none".to_string()
            },
            sandbox_mode: r.sandbox_mode == 1,
            accept_online_pix: r.accept_online_pix == 1,
            accept_online_card: r.accept_online_card == 1,
            require_customer_password: r.require_customer_password == 1,
        }
    } else {
        PublicGatewaySummary {
            policy: "optional".to_string(),
            active_provider: "none".to_string(),
            sandbox_mode: true,
            accept_online_pix: true,
            accept_online_card: true,
            require_customer_password: false,
        }
    }
}

pub async fn load_online_payment_by_rastreio(
    db: &MySqlPool,
    rastreio: &str,
) -> Option<OnlinePaymentDto> {
    let _ = ensure_gateway_tables(db).await;
    sqlx::query_as::<_, OnlinePaymentDto>(
        r#"
        SELECT provider, method, external_id, status,
               CAST(amount_cents AS SIGNED) AS amount_cents,
               qr_code, qr_code_base64, checkout_url
        FROM deliv_online_payments
        WHERE rastreio = ?
        LIMIT 1
        "#,
    )
    .bind(rastreio.trim())
    .fetch_optional(db)
    .await
    .ok()
    .flatten()
}

async fn get_config(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<GatewayConfigResponse>> {
    if let Some(r) = load_gateway_config(&state.db, claims.cliente_id).await? {
        Ok(Json(GatewayConfigResponse {
            policy: r.policy,
            active_provider: r.active_provider,
            sandbox_mode: r.sandbox_mode == 1,
            accept_online_pix: r.accept_online_pix == 1,
            accept_online_card: r.accept_online_card == 1,
            mp_public_key: r.mp_public_key,
            has_mp_token: !r.mp_access_token.trim().is_empty(),
            has_ps_token: !r.ps_token.trim().is_empty(),
            ps_public_key: r.ps_public_key.unwrap_or_default(),
            require_customer_password: r.require_customer_password == 1,
        }))
    } else {
        Ok(Json(GatewayConfigResponse {
            policy: "optional".to_string(),
            active_provider: "none".to_string(),
            sandbox_mode: true,
            accept_online_pix: true,
            accept_online_card: true,
            mp_public_key: String::new(),
            has_mp_token: false,
            has_ps_token: false,
            ps_public_key: String::new(),
            require_customer_password: false,
        }))
    }
}

async fn save_config(
    State(state): State<AppState>,
    claims: Claims,
    Json(p): Json<SaveGatewayPayload>,
) -> ApiResult<Json<Value>> {
    ensure_gateway_tables(&state.db).await?;
    let existing = load_gateway_config(&state.db, claims.cliente_id).await?;

    let policy = match p.policy.as_deref() {
        Some("mandatory") => "mandatory".to_string(),
        Some("presencial_only") => "presencial_only".to_string(),
        Some("optional") => "optional".to_string(),
        _ => existing
            .as_ref()
            .map(|r| r.policy.clone())
            .unwrap_or_else(|| "optional".to_string()),
    };

    let active_provider = match p.active_provider.as_deref() {
        Some("mercadopago") => "mercadopago".to_string(),
        Some("pagseguro") => "pagseguro".to_string(),
        Some("none") => "none".to_string(),
        _ => existing
            .as_ref()
            .map(|r| r.active_provider.clone())
            .unwrap_or_else(|| "none".to_string()),
    };

    let sandbox_mode = p
        .sandbox_mode
        .map(|b| if b { 1i8 } else { 0i8 })
        .unwrap_or_else(|| existing.as_ref().map(|r| r.sandbox_mode).unwrap_or(1));
    let accept_online_pix = p
        .accept_online_pix
        .map(|b| if b { 1i8 } else { 0i8 })
        .unwrap_or_else(|| existing.as_ref().map(|r| r.accept_online_pix).unwrap_or(1));
    let accept_online_card = p
        .accept_online_card
        .map(|b| if b { 1i8 } else { 0i8 })
        .unwrap_or_else(|| existing.as_ref().map(|r| r.accept_online_card).unwrap_or(1));

    let mp_public_key = p
        .mp_public_key
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| existing.as_ref().map(|r| r.mp_public_key.clone()).unwrap_or_default());

    let in_mp_tok = p.mp_access_token.map(|s| s.trim().to_string()).unwrap_or_default();
    let mp_access_token = if !in_mp_tok.is_empty() {
        in_mp_tok
    } else {
        existing
            .as_ref()
            .map(|r| r.mp_access_token.clone())
            .unwrap_or_default()
    };

    let in_ps_tok = p.ps_token.map(|s| s.trim().to_string()).unwrap_or_default();
    let ps_token = if !in_ps_tok.is_empty() {
        in_ps_tok
    } else {
        existing
            .as_ref()
            .map(|r| r.ps_token.clone())
            .unwrap_or_default()
    };

    let ps_public_key = p
        .ps_public_key
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| {
            existing
                .as_ref()
                .and_then(|r| r.ps_public_key.clone())
                .unwrap_or_default()
        });

    let require_customer_password = p
        .require_customer_password
        .map(|b| if b { 1i8 } else { 0i8 })
        .unwrap_or_else(|| {
            existing
                .as_ref()
                .map(|r| r.require_customer_password)
                .unwrap_or(0)
        });

    sqlx::query(
        r#"
        INSERT INTO deliv_payment_gateways
            (cliente_id, policy, active_provider, sandbox_mode, accept_online_pix, accept_online_card,
             mp_public_key, mp_access_token, ps_token, ps_public_key, require_customer_password)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            policy = VALUES(policy),
            active_provider = VALUES(active_provider),
            sandbox_mode = VALUES(sandbox_mode),
            accept_online_pix = VALUES(accept_online_pix),
            accept_online_card = VALUES(accept_online_card),
            mp_public_key = VALUES(mp_public_key),
            mp_access_token = VALUES(mp_access_token),
            ps_token = VALUES(ps_token),
            ps_public_key = VALUES(ps_public_key),
            require_customer_password = VALUES(require_customer_password)
        "#,
    )
    .bind(claims.cliente_id)
    .bind(&policy)
    .bind(&active_provider)
    .bind(sandbox_mode)
    .bind(accept_online_pix)
    .bind(accept_online_card)
    .bind(&mp_public_key)
    .bind(&mp_access_token)
    .bind(&ps_token)
    .bind(&ps_public_key)
    .bind(require_customer_password)
    .execute(&state.db)
    .await?;

    Ok(Json(json!({ "ok": true })))
}

async fn test_gateway(
    State(state): State<AppState>,
    claims: Claims,
) -> ApiResult<Json<Value>> {
    let cfg = load_gateway_config(&state.db, claims.cliente_id)
        .await?
        .ok_or_else(|| AppError::BadRequest("Salve as credenciais primeiro.".into()))?;

    let http = build_http();
    match cfg.active_provider.as_str() {
        "mercadopago" => {
            if cfg.mp_access_token.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "Informe o Access Token do Mercado Pago.".into(),
                ));
            }
            let resp = http
                .get("https://api.mercadopago.com/users/me")
                .bearer_auth(cfg.mp_access_token.trim())
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Falha de rede Mercado Pago: {e}")))?;
            let st = resp.status();
            let txt = resp.text().await.unwrap_or_default();
            if !st.is_success() {
                return Err(AppError::BadRequest(format!(
                    "Mercado Pago recusou o token ({}): {}",
                    st.as_u16(),
                    txt
                )));
            }
            let v: Value = serde_json::from_str(&txt).unwrap_or_else(|_| json!({}));
            let nickname = v
                .get("nickname")
                .or_else(|| v.get("email"))
                .and_then(|x| x.as_str())
                .unwrap_or("Conta Mercado Pago");
            let is_live_token = cfg.mp_access_token.trim().starts_with("APP_USR-");
            if is_live_token {
                // Valida se a aplicação já teve as credenciais de produção ativadas no Mercado Pago
                let probe = http
                    .post("https://api.mercadopago.com/v1/payments")
                    .bearer_auth(cfg.mp_access_token.trim())
                    .header("X-Idempotency-Key", format!("fortal-probe-{}", Utc::now().timestamp()))
                    .json(&json!({}))
                    .send()
                    .await;
                if let Ok(pr) = probe {
                    let pst = pr.status().as_u16();
                    let ptxt = pr.text().await.unwrap_or_default();
                    if pst == 401 && ptxt.contains("Unauthorized use of live credentials") {
                        return Err(AppError::BadRequest(
                            "Token válido, MAS suas Credenciais de Produção (APP_USR-) ainda não foram ativadas no Mercado Pago! Abra mercadopago.com.br/developers → sua aplicação → clique em 'Ativar credenciais de produção' (ou use o Access Token de Teste 'TEST-...' para testar agora).".into(),
                        ));
                    }
                }
            }
            Ok(Json(json!({
                "ok": true,
                "provider": "mercadopago",
                "account_label": nickname,
                "message": format!(
                    "Conectado ao Mercado Pago ({nickname} · {})!",
                    if is_live_token { "Produção" } else { "Teste / Sandbox" }
                ),
            })))
        }
        "pagseguro" => {
            if cfg.ps_token.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "Informe o Token do PagSeguro / PagBank.".into(),
                ));
            }
            let base = if cfg.sandbox_mode == 1 {
                "https://sandbox.api.pagseguro.com"
            } else {
                "https://api.pagseguro.com"
            };
            let resp = http
                .get(format!("{base}/public-keys/card"))
                .bearer_auth(cfg.ps_token.trim())
                .send()
                .await
                .map_err(|e| AppError::Internal(format!("Falha de rede PagSeguro: {e}")))?;
            let st = resp.status();
            let txt = resp.text().await.unwrap_or_default();
            if !st.is_success() {
                return Err(AppError::BadRequest(format!(
                    "PagSeguro recusou o token ({}): {}",
                    st.as_u16(),
                    txt
                )));
            }
            Ok(Json(json!({
                "ok": true,
                "provider": "pagseguro",
                "account_label": if cfg.sandbox_mode == 1 { "PagBank Sandbox" } else { "PagBank Produção" },
                "message": "Conectado ao PagSeguro / PagBank com sucesso!",
            })))
        }
        _ => Err(AppError::BadRequest(
            "Selecione Mercado Pago ou PagSeguro antes de testar.".into(),
        )),
    }
}

#[derive(FromRow)]
struct OrderForPaymentRow {
    pedido_num: i32,
    pedido_sequencial: i32,
    cliente_id: i32,
    total: i32,
    meio_pagamento: String,
    rastreio: String,
    store_name: Option<String>,
    customer_name: Option<String>,
    customer_email: Option<String>,
}

async fn create_online_payment(
    State(state): State<AppState>,
    Path(rastreio): Path<String>,
) -> ApiResult<Json<OnlinePaymentDto>> {
    ensure_gateway_tables(&state.db).await?;

    // Idempotência: se já existe cobrança criada para este rastreio, devolve direto
    if let Some(existing) = load_online_payment_by_rastreio(&state.db, &rastreio).await {
        return Ok(Json(existing));
    }

    let order = sqlx::query_as::<_, OrderForPaymentRow>(
        r#"
        SELECT d.pedido_num, d.pedido_sequencial, d.cliente_id,
               CAST(d.total AS SIGNED) AS total,
               d.meio_pagamento, d.rastreio,
               dc.nome AS store_name,
               du.nome AS customer_name,
               du.email AS customer_email
        FROM deliv_pedidos AS d
        LEFT JOIN deliv_cliente AS dc ON dc.id = d.cliente_id
        LEFT JOIN deliv_user AS du ON du.id = d.user_id
        WHERE d.rastreio = ?
        LIMIT 1
        "#,
    )
    .bind(rastreio.trim())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("Pedido não encontrado".into()))?;

    let cfg = load_gateway_config(&state.db, order.cliente_id)
        .await?
        .ok_or_else(|| AppError::BadRequest("Gateway de pagamento online não configurado.".into()))?;

    let pm_lower = order.meio_pagamento.to_lowercase();
    let method = if pm_lower.contains("pix") {
        "pix"
    } else {
        "card"
    };

    let amount_cents = order.total.max(1);
    let amount_reais = (amount_cents as f64) / 100.0;
    let store_name = order
        .store_name
        .unwrap_or_else(|| "FortalDelivery".to_string());
    let customer_name = order
        .customer_name
        .unwrap_or_else(|| "Cliente".to_string());
    let customer_email = order
        .customer_email
        .filter(|e| e.contains('@'))
        .unwrap_or_else(|| "cliente@fortaldelivery.com.br".to_string());
    let title = format!("Pedido #{} - {}", order.pedido_sequencial, store_name);

    let http = build_http();
    let dto = match cfg.active_provider.as_str() {
        "mercadopago" => {
            if cfg.mp_access_token.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "Access Token do Mercado Pago não configurado.".into(),
                ));
            }
            if method == "pix" {
                let idem_key = format!("fortal-pix-{}", order.rastreio);
                let resp = http
                    .post("https://api.mercadopago.com/v1/payments")
                    .bearer_auth(cfg.mp_access_token.trim())
                    .header("X-Idempotency-Key", idem_key)
                    .json(&json!({
                        "transaction_amount": (amount_reais * 100.0).round() / 100.0,
                        "description": title,
                        "payment_method_id": "pix",
                        "external_reference": order.rastreio,
                        "payer": {
                            "email": customer_email,
                            "first_name": customer_name,
                        }
                    }))
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("Erro Mercado Pago PIX: {e}")))?;

                let st = resp.status();
                let txt = resp.text().await.unwrap_or_default();
                if !st.is_success() {
                    if st.as_u16() == 401 && txt.contains("Unauthorized use of live credentials") {
                        return Err(AppError::BadRequest(
                            "Mercado Pago bloqueou o PIX porque as Credenciais de Produção (APP_USR-) ainda não foram ativadas na sua conta Mercado Pago Developers. Ative produção lá ou use o token de teste (TEST-...).".into(),
                        ));
                    }
                    return Err(AppError::BadRequest(format!(
                        "Mercado Pago recusou PIX ({}): {}",
                        st.as_u16(),
                        txt
                    )));
                }
                let v: Value = serde_json::from_str(&txt).unwrap_or_else(|_| json!({}));
                let ext_id = v
                    .get("id")
                    .map(|x| x.to_string().trim_matches('"').to_string())
                    .unwrap_or_default();
                let qr_code = v
                    .pointer("/point_of_interaction/transaction_data/qr_code")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());
                let qr_b64 = v
                    .pointer("/point_of_interaction/transaction_data/qr_code_base64")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());
                let ticket_url = v
                    .pointer("/point_of_interaction/transaction_data/ticket_url")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());

                OnlinePaymentDto {
                    provider: "mercadopago".to_string(),
                    method: "pix".to_string(),
                    external_id: ext_id,
                    status: "pending".to_string(),
                    amount_cents,
                    qr_code,
                    qr_code_base64: qr_b64,
                    checkout_url: ticket_url,
                }
            } else {
                // Mercado Pago Checkout Pro (Cartão de Crédito / Débito)
                let resp = http
                    .post("https://api.mercadopago.com/checkout/preferences")
                    .bearer_auth(cfg.mp_access_token.trim())
                    .json(&json!({
                        "items": [{
                            "title": title,
                            "quantity": 1,
                            "currency_id": "BRL",
                            "unit_price": (amount_reais * 100.0).round() / 100.0
                        }],
                        "external_reference": order.rastreio,
                        "payer": {
                            "name": customer_name,
                            "email": customer_email
                        }
                    }))
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("Erro Mercado Pago Cartão: {e}")))?;

                let st = resp.status();
                let txt = resp.text().await.unwrap_or_default();
                if !st.is_success() {
                    if st.as_u16() == 401 && txt.contains("Unauthorized use of live credentials") {
                        return Err(AppError::BadRequest(
                            "Mercado Pago bloqueou o Cartão porque as Credenciais de Produção (APP_USR-) ainda não foram ativadas na sua conta Mercado Pago Developers. Ative produção lá ou use o token de teste (TEST-...).".into(),
                        ));
                    }
                    return Err(AppError::BadRequest(format!(
                        "Mercado Pago recusou Checkout ({}): {}",
                        st.as_u16(),
                        txt
                    )));
                }
                let v: Value = serde_json::from_str(&txt).unwrap_or_else(|_| json!({}));
                let ext_id = v
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string();
                let checkout_url = if cfg.sandbox_mode == 1 {
                    v.get("sandbox_init_point")
                        .or_else(|| v.get("init_point"))
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_string())
                } else {
                    v.get("init_point")
                        .and_then(|x| x.as_str())
                        .map(|s| s.to_string())
                };

                OnlinePaymentDto {
                    provider: "mercadopago".to_string(),
                    method: "card".to_string(),
                    external_id: ext_id,
                    status: "pending".to_string(),
                    amount_cents,
                    qr_code: None,
                    qr_code_base64: None,
                    checkout_url,
                }
            }
        }
        "pagseguro" => {
            if cfg.ps_token.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "Token do PagSeguro / PagBank não configurado.".into(),
                ));
            }
            let base = if cfg.sandbox_mode == 1 {
                "https://sandbox.api.pagseguro.com"
            } else {
                "https://api.pagseguro.com"
            };
            if method == "pix" {
                let resp = http
                    .post(format!("{base}/orders"))
                    .bearer_auth(cfg.ps_token.trim())
                    .json(&json!({
                        "reference_id": order.rastreio,
                        "customer": {
                            "name": customer_name,
                            "email": customer_email,
                            "tax_id": "12345678909"
                        },
                        "items": [{
                            "name": title,
                            "quantity": 1,
                            "unit_amount": amount_cents
                        }],
                        "qr_codes": [{
                            "amount": { "value": amount_cents }
                        }]
                    }))
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("Erro PagSeguro PIX: {e}")))?;

                let st = resp.status();
                let txt = resp.text().await.unwrap_or_default();
                if !st.is_success() {
                    return Err(AppError::BadRequest(format!(
                        "PagSeguro recusou PIX ({}): {}",
                        st.as_u16(),
                        txt
                    )));
                }
                let v: Value = serde_json::from_str(&txt).unwrap_or_else(|_| json!({}));
                let ext_id = v
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string();
                let qr_code = v
                    .pointer("/qr_codes/0/text")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());

                OnlinePaymentDto {
                    provider: "pagseguro".to_string(),
                    method: "pix".to_string(),
                    external_id: ext_id,
                    status: "pending".to_string(),
                    amount_cents,
                    qr_code,
                    qr_code_base64: None,
                    checkout_url: None,
                }
            } else {
                // PagBank Checkout hospedado (Cartão de Crédito / Débito)
                let resp = http
                    .post(format!("{base}/checkouts"))
                    .bearer_auth(cfg.ps_token.trim())
                    .json(&json!({
                        "reference_id": order.rastreio,
                        "customer": {
                            "name": customer_name,
                            "email": customer_email
                        },
                        "items": [{
                            "reference_id": order.rastreio,
                            "name": title,
                            "quantity": 1,
                            "unit_amount": amount_cents
                        }],
                        "payment_methods": [
                            { "type": "CREDIT_CARD" },
                            { "type": "DEBIT_CARD" },
                            { "type": "PIX" }
                        ]
                    }))
                    .send()
                    .await
                    .map_err(|e| AppError::Internal(format!("Erro PagSeguro Checkout: {e}")))?;

                let st = resp.status();
                let txt = resp.text().await.unwrap_or_default();
                if !st.is_success() {
                    return Err(AppError::BadRequest(format!(
                        "PagSeguro recusou Checkout ({}): {}",
                        st.as_u16(),
                        txt
                    )));
                }
                let v: Value = serde_json::from_str(&txt).unwrap_or_else(|_| json!({}));
                let ext_id = v
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string();
                let checkout_url = v
                    .get("links")
                    .and_then(|l| l.as_array())
                    .and_then(|arr| {
                        arr.iter()
                            .find(|item| item.get("rel").and_then(|r| r.as_str()) == Some("PAY"))
                    })
                    .and_then(|item| item.get("href"))
                    .and_then(|h| h.as_str())
                    .map(|s| s.to_string());

                OnlinePaymentDto {
                    provider: "pagseguro".to_string(),
                    method: "card".to_string(),
                    external_id: ext_id,
                    status: "pending".to_string(),
                    amount_cents,
                    qr_code: None,
                    qr_code_base64: None,
                    checkout_url,
                }
            }
        }
        _ => {
            return Err(AppError::BadRequest(
                "Nenhum gateway de pagamento online ativo nesta loja.".into(),
            ));
        }
    };

    let _ = sqlx::query(
        r#"
        INSERT INTO deliv_online_payments
            (cliente_id, pedido_num, rastreio, provider, method, external_id, status, amount_cents, qr_code, qr_code_base64, checkout_url)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON DUPLICATE KEY UPDATE
            external_id = VALUES(external_id),
            qr_code = VALUES(qr_code),
            qr_code_base64 = VALUES(qr_code_base64),
            checkout_url = VALUES(checkout_url)
        "#,
    )
    .bind(order.cliente_id)
    .bind(order.pedido_num)
    .bind(&order.rastreio)
    .bind(&dto.provider)
    .bind(&dto.method)
    .bind(&dto.external_id)
    .bind(&dto.status)
    .bind(dto.amount_cents)
    .bind(&dto.qr_code)
    .bind(&dto.qr_code_base64)
    .bind(&dto.checkout_url)
    .execute(&state.db)
    .await;

    Ok(Json(dto))
}

async fn mark_payment_approved(db: &MySqlPool, rastreio: &str) {
    let now = Utc::now().naive_utc();
    let _ = sqlx::query(
        "UPDATE deliv_online_payments SET status = 'approved', paid_at = COALESCE(paid_at, ?) WHERE rastreio = ?",
    )
    .bind(now)
    .bind(rastreio)
    .execute(db)
    .await;

    // Marca também dentro do JSON dados_entrega do pedido para o painel exibir "PAGO ONLINE"
    // e libera o pedido (status 7 -> 1) para aparecer na tela de Novos Pedidos da loja!
    let raw: Option<(i32, i32, i32, i32, Option<String>)> = sqlx::query_as(
        "SELECT pedido_num, cliente_id, user_id, CAST(status AS SIGNED), dados_entrega FROM deliv_pedidos WHERE rastreio = ? LIMIT 1",
    )
    .bind(rastreio)
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    if let Some((pnum, cid, uid, prev_status, dados_str)) = raw {
        let mut obj = dados_str
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .unwrap_or_else(|| json!({}));
        if let Some(map) = obj.as_object_mut() {
            map.insert("pagamento_online_status".to_string(), json!("approved"));
            map.insert("pagamento_registrado".to_string(), json!(true));
        }
        let updated = serde_json::to_string(&obj).unwrap_or_else(|_| "{}".to_string());
        let new_status = if prev_status == 7 { 1 } else { prev_status };
        let _ = sqlx::query(
            "UPDATE deliv_pedidos SET dados_entrega = ?, status = ? WHERE pedido_num = ?",
        )
        .bind(&updated)
        .bind(new_status)
        .bind(pnum)
        .execute(db)
        .await;

        if prev_status == 7 {
            let _ = sqlx::query(
                "INSERT INTO deliv_pedidos_eventos (pedido_num, status) VALUES (?, 1)",
            )
            .bind(pnum)
            .execute(db)
            .await;

            // Credita carimbo/pontos do Cartão Fidelidade somente após pagamento online aprovado
            let loyalty_logged_in = obj
                .get("loyalty_logged_in")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let loyalty_eligible_cents = obj
                .get("loyalty_eligible_cents")
                .and_then(|v| v.as_i64())
                .unwrap_or(0) as i32;
            if loyalty_logged_in && uid > 0 {
                let _ = crate::routes::reports_settings::apply_loyalty_for_order(
                    db,
                    cid,
                    uid,
                    pnum,
                    loyalty_eligible_cents,
                    0,
                    true,
                )
                .await;
            }

            let db_wa = db.clone();
            tokio::spawn(async move {
                crate::routes::chatbot::notify_order_status_whatsapp(db_wa, cid, pnum, 1).await;
            });
        }
    }
}

pub async fn sync_single_payment_status(
    db: &MySqlPool,
    rastreio: &str,
) -> Option<OnlinePaymentDto> {
    let mut pay = load_online_payment_by_rastreio(db, rastreio).await?;
    if pay.status == "approved" || pay.status == "expired" {
        return Some(pay);
    }

    let cliente_id: Option<i32> = sqlx::query_scalar(
        "SELECT cliente_id FROM deliv_online_payments WHERE rastreio = ? LIMIT 1",
    )
    .bind(rastreio.trim())
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    if let Some(cid) = cliente_id {
        if let Ok(Some(cfg)) = load_gateway_config(db, cid).await {
            let http = build_http();
            if pay.provider == "mercadopago" && !cfg.mp_access_token.trim().is_empty() {
                let url = if pay.method == "pix" && !pay.external_id.is_empty() {
                    format!("https://api.mercadopago.com/v1/payments/{}", pay.external_id)
                } else {
                    format!(
                        "https://api.mercadopago.com/v1/payments/search?external_reference={}",
                        rastreio.trim()
                    )
                };
                if let Ok(resp) = http
                    .get(&url)
                    .bearer_auth(cfg.mp_access_token.trim())
                    .send()
                    .await
                {
                    if let Ok(v) = resp.json::<Value>().await {
                        let st_str = v
                            .get("status")
                            .and_then(|s| s.as_str())
                            .or_else(|| {
                                v.pointer("/results/0/status").and_then(|s| s.as_str())
                            })
                            .unwrap_or("pending");
                        if st_str == "approved" {
                            mark_payment_approved(db, rastreio.trim()).await;
                            pay.status = "approved".to_string();
                            return Some(pay);
                        } else if st_str == "rejected" || st_str == "cancelled" {
                            let _ = sqlx::query(
                                "UPDATE deliv_online_payments SET status = ? WHERE rastreio = ?",
                            )
                            .bind(st_str)
                            .bind(rastreio.trim())
                            .execute(db)
                            .await;
                            let _ = sqlx::query(
                                "UPDATE deliv_pedidos SET status = 5 WHERE rastreio = ? AND status = 7",
                            )
                            .bind(rastreio.trim())
                            .execute(db)
                            .await;
                            pay.status = st_str.to_string();
                            return Some(pay);
                        }
                    }
                }
            } else if pay.provider == "pagseguro"
                && !cfg.ps_token.trim().is_empty()
                && !pay.external_id.is_empty()
            {
                let base = if cfg.sandbox_mode == 1 {
                    "https://sandbox.api.pagseguro.com"
                } else {
                    "https://api.pagseguro.com"
                };
                let endpoint = if pay.method == "pix" {
                    format!("{base}/orders/{}", pay.external_id)
                } else {
                    format!("{base}/checkouts/{}", pay.external_id)
                };
                if let Ok(resp) = http
                    .get(&endpoint)
                    .bearer_auth(cfg.ps_token.trim())
                    .send()
                    .await
                {
                    if let Ok(v) = resp.json::<Value>().await {
                        let charge_paid = v
                            .get("charges")
                            .and_then(|c| c.as_array())
                            .map(|arr| {
                                arr.iter().any(|ch| {
                                    ch.get("status").and_then(|s| s.as_str()) == Some("PAID")
                                })
                            })
                            .unwrap_or(false);
                        let top_paid = v.get("status").and_then(|s| s.as_str()) == Some("PAID");
                        if charge_paid || top_paid {
                            mark_payment_approved(db, rastreio.trim()).await;
                            pay.status = "approved".to_string();
                            return Some(pay);
                        }
                    }
                }
            }
        }
    }

    // Só expira se ainda estiver pendente após consultar o gateway (Totem: 3 min | Cardápio Online: 10 min)
    let age_and_totem: Option<(i64, i32)> = sqlx::query_as(
        r#"
        SELECT TIMESTAMPDIFF(SECOND, op.created_at, UTC_TIMESTAMP()) AS elapsed_secs,
               CASE WHEN p.dados_entrega LIKE '%Totem%' OR p.dados_entrega LIKE '%"origem":"totem"%' THEN 1 ELSE 0 END AS is_totem
        FROM deliv_online_payments AS op
        LEFT JOIN deliv_pedidos AS p ON p.rastreio = op.rastreio
        WHERE op.rastreio = ?
        LIMIT 1
        "#,
    )
    .bind(rastreio.trim())
    .fetch_optional(db)
    .await
    .ok()
    .flatten();

    if let Some((elapsed, is_totem)) = age_and_totem {
        let max_secs = if is_totem == 1 { 180 } else { 600 };
        if elapsed > max_secs {
            let _ = sqlx::query(
                "UPDATE deliv_online_payments SET status = 'expired' WHERE rastreio = ? AND status != 'approved'",
            )
            .bind(rastreio.trim())
            .execute(db)
            .await;
            let _ = sqlx::query(
                "UPDATE deliv_pedidos SET status = 5 WHERE rastreio = ? AND status = 7",
            )
            .bind(rastreio.trim())
            .execute(db)
            .await;
            pay.status = "expired".to_string();
        }
    }

    Some(pay)
}

pub fn spawn_payment_reconciler(db: MySqlPool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            ticker.tick().await;
            let pending: Vec<String> = sqlx::query_scalar(
                r#"
                SELECT rastreio
                FROM deliv_online_payments
                WHERE status = 'pending'
                  AND created_at >= DATE_SUB(UTC_TIMESTAMP(), INTERVAL 30 MINUTE)
                ORDER BY id DESC
                LIMIT 20
                "#,
            )
            .fetch_all(&db)
            .await
            .unwrap_or_default();

            for r in pending {
                let _ = sync_single_payment_status(&db, &r).await;
            }
        }
    });
}

async fn check_online_payment_status(
    State(state): State<AppState>,
    Path(rastreio): Path<String>,
) -> ApiResult<Json<OnlinePaymentDto>> {
    let Some(pay) = sync_single_payment_status(&state.db, &rastreio).await else {
        return Err(AppError::NotFound("Cobrança online não encontrada".into()));
    };
    Ok(Json(pay))
}

async fn handle_webhook(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    tracing::info!("Webhook pagamento recebido ({provider}): {body}");
    // Se vier reference_id / external_reference com status PAID/approved, marca aprovado
    let ext_ref = body
        .get("reference_id")
        .or_else(|| body.get("external_reference"))
        .and_then(|x| x.as_str());
    let is_paid = body
        .get("charges")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .any(|ch| ch.get("status").and_then(|s| s.as_str()) == Some("PAID"))
        })
        .unwrap_or(false)
        || matches!(
            body.get("status").and_then(|s| s.as_str()),
            Some("PAID") | Some("approved")
        );

    if let (Some(rastreio), true) = (ext_ref, is_paid) {
        mark_payment_approved(&state.db, rastreio).await;
    } else if let Some(data_id) = body
        .pointer("/data/id")
        .and_then(|x| x.as_str().map(str::to_string).or_else(|| x.as_i64().map(|n| n.to_string())))
    {
        if let Ok(Some(rastreio)) = sqlx::query_scalar::<_, String>(
            "SELECT rastreio FROM deliv_online_payments WHERE external_id = ? LIMIT 1",
        )
        .bind(&data_id)
        .fetch_optional(&state.db)
        .await
        {
            let _ = sync_single_payment_status(&state.db, &rastreio).await;
        }
    }

    Ok(Json(json!({ "ok": true })))
}
